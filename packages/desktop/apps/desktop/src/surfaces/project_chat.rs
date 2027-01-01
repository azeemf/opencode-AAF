//! Desktop host adapter for `opencode-feature-project-chat` (`features/project-chat`).
//!
//! The shell calls in from few places, a line or two each: Home's project rows, menu and sessions
//! column, the session page, the project's settings and the SSE dispatch.

use opencode_feature_project_chat::view::{self, BESIDE_MIN_ROOM};
use opencode_feature_project_chat::{Chat, Job, ProjectChatHost, Session, State, Status, Tiles};
use opencode_kernel::{Feature, KernelBuilder, Slot};
use opencode_kit::model::Project;
use rune::{Cx, El, Tx};
use session_view::palette::Pal;

use crate::plugin_host::services::session::owners;
use crate::{App, Route};

pub(crate) use opencode_feature_project_chat::{CHANGED_EVENT, changed, open_chat};

static PROJECT_CHAT: Slot<State> = Slot::new();

#[derive(Default)]
struct TileLoads(std::collections::HashSet<String>);

static TILE_LOADS: Slot<TileLoads> = Slot::new();

thread_local! {
    /// The timeline measure of the tiled pane being drawn, if any.
    static TILE_CONTENT_W: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// The tiled pane's timeline width for the current frame, for `TimelineHost::content_width`.
pub(crate) fn tile_content_width() -> Option<f32> {
    TILE_CONTENT_W.with(std::cell::Cell::get)
}

fn with_tile_content_width<R>(width: f32, f: impl FnOnce() -> R) -> R {
    let prev = TILE_CONTENT_W.with(|cell| cell.replace(Some(width)));
    let out = f();
    TILE_CONTENT_W.with(|cell| cell.set(prev));
    out
}

/// The thread sessions of the open tiled project chat.
pub(crate) fn tile_sessions(s: &App) -> Vec<String> {
    let st = s.project_chat_untracked();
    let Tiles::Open { chat } = &st.tiles else { return Vec::new() };
    st.chats
        .iter()
        .find(|c| c.id == *chat)
        .map(|chat| chat.threads.iter().filter_map(|thread| thread.session.clone()).collect())
        .unwrap_or_default()
}

/// Whether `session` is one of the open tiled project chat's thread sessions.
pub(crate) fn tiles_contains(s: &App, session: &str) -> bool {
    if session.is_empty() {
        return false;
    }
    let st = s.project_chat_untracked();
    let Tiles::Open { chat } = &st.tiles else { return false };
    st.chats
        .iter()
        .find(|c| c.id == *chat)
        .is_some_and(|chat| chat.threads.iter().any(|thread| thread.session.as_deref() == Some(session)))
}

/// Keeps the tiled chat panes' transcripts resident while their grid is open.
pub(crate) fn keep_tile_sessions(s: &App, keep: &mut Vec<String>) {
    keep.extend(tile_sessions(s));
}

/// The owner that marks threads in session lists, named as the server's plugin is.
const OWNER: &str = "opencode.project-chat";
/// Sessions listed beside a project's chat.
const SESSIONS: usize = 8;

impl ProjectChatHost for App {
    crate::kernel::impl_app_slot_methods!(
        PROJECT_CHAT => get: project_chat, untracked: project_chat_untracked, mut: project_chat_mut -> State
    );
    crate::kernel::delegate_app_host_methods!(active_server);
    crate::kernel::impl_app_spawn_reply_job!(Job, opencode_feature_project_chat::execute, opencode_feature_project_chat::apply);

    fn connected(&self) -> bool {
        self.live_server_ref().is_some() && !crate::launch::waiting(self)
    }

    fn on_home(&self) -> bool {
        *self.route == Route::Home
    }

    fn open_session(&mut self, id: &str, tx: &mut Tx) {
        self.close_settings();
        self.open(id, tx);
    }

    fn new_session(&mut self, directory: &str, tx: &mut Tx) {
        self.new_session_in(directory, tx);
    }

    fn sessions(&self, chat: &Chat) -> Vec<Session> {
        let same = |p: &&Project| opencode_kit::path::same(&p.directory, &chat.directory);
        let Some(project) = self.projects.iter().find(|p| p.id == chat.id).or_else(|| self.projects.iter().find(same)) else {
            return vec![];
        };
        self.home_roots(Some(project))
            .filter(|info| !chat.holds(&info.id))
            .take(SESSIONS)
            .map(|info| Session { id: info.id.to_string(), title: info.title.to_string() })
            .collect()
    }

    fn live_session_view(&self, session: &str, p: &Pal, content_w: f32) -> Option<El> {
        let transcript = rune::Tracked::untracked(&self.transcripts).get(session)?;
        if transcript.messages.is_empty() {
            return None;
        }
        Some(with_tile_content_width(content_w, || session_view::read_only(self, p, session, Some(transcript))))
    }

    fn load_tiles(&mut self, tx: &mut Tx) {
        let sessions = tile_sessions(self);
        let (missing, clear) = {
            let loads = self.kernel.slots.untracked(&TILE_LOADS);
            if sessions.is_empty() {
                (Vec::new(), !loads.0.is_empty())
            } else {
                (
                    sessions
                        .iter()
                        .filter(|id| !loads.0.contains(*id) && !rune::Tracked::untracked(&self.transcripts).contains_key(*id))
                        .cloned()
                        .collect::<Vec<_>>(),
                    false,
                )
            }
        };
        if clear {
            self.kernel.slots.get_mut(&TILE_LOADS).0.clear();
            return;
        }
        if missing.is_empty() || !self.live() || !self.connected() {
            if sessions.is_empty() {
                return;
            }
            let has_extra = {
                let loads = self.kernel.slots.untracked(&TILE_LOADS);
                loads.0.iter().any(|id| !sessions.contains(id))
            };
            if has_extra {
                let loads = self.kernel.slots.get_mut(&TILE_LOADS);
                loads.0.retain(|id| sessions.contains(id));
            }
            return;
        }
        {
            let loads = self.kernel.slots.get_mut(&TILE_LOADS);
            loads.0.retain(|id| sessions.contains(id));
            for id in &missing {
                loads.0.insert(id.clone());
            }
        }
        for id in missing {
            self.open_page(&id, tx);
        }
    }

    fn mark_threads(&mut self, before: &[Chat]) {
        let sessions = |chats: &[Chat]| -> std::collections::BTreeSet<String> {
            chats.iter().flat_map(|c| &c.threads).filter_map(|t| t.session.clone()).collect()
        };
        let now = sessions(&self.project_chat_untracked().chats);
        for gone in sessions(before).difference(&now) {
            owners::set_owner(self, OWNER, None, gone.clone(), None);
        }
        for id in now {
            let badge = Some(opencode_i18n::t!("rune.projectChat.thread").to_owned());
            let spec = opencode_plugin_spec::SessionOwnerSpec { badge, ..Default::default() };
            owners::set_owner(self, OWNER, None, id, Some(spec));
        }
    }
}

/// Home's section for `project`: its chat and threads.
pub(crate) fn home_section(s: &App, p: &Pal, project: &Project) -> Option<El> {
    view::home_section(s, p, &project.id, &project.directory)
}

/// Whether Home's session list holds session `id`. Threads show under their project, and so does
/// the chat once Home is on that project.
pub(crate) fn listed(s: &App, id: &str, project_selected: bool) -> bool {
    s.project_chat().chat_with(id).is_none_or(|chat| chat.session == id && !project_selected)
}

/// The badge for `project`'s row on Home, and what it depends on.
pub(crate) fn badge(s: &App, p: &Pal, project: &Project) -> Option<El> {
    s.project_chat().chat_of(&project.id, &project.directory).and_then(|chat| view::badge(p, chat))
}

pub(crate) fn badge_stamp(s: &App, project: &Project) -> (usize, usize) {
    let chat = s.project_chat().chat_of(&project.id, &project.directory);
    chat.map_or((0, 0), |chat| (chat.count(Status::Waiting), chat.count(Status::Working)))
}

pub(crate) fn settings_section(s: &App, p: &Pal, directory: &str) -> Option<El> {
    let project = crate::projects::ProjectsHost::projects(s).iter().find(|x| opencode_kit::path::same(&x.directory, directory))?;
    view::settings_section(s, p, &project.id, &project.directory)
}

/// `id`'s session page, with its project's chat, threads and sessions beside it where the project
/// has a chat and the page's panel has room. Asks the layout only whether it has, so a resize
/// rebuilds nothing until that changes.
pub(crate) fn session_page(s: &App, p: &Pal, id: &str, cx: &mut Cx<App>) -> El {
    let chat = chat_beside(s, id);
    if let Some(chat) = chat
        && s.project_chat().tiles_open_for(&chat.id)
    {
        let threads = chat.threads.len();
        let (columns, row_h) = cx
            .layout_with("panel", move |r| {
                let columns = view::tile_columns(r[2]);
                let rows = threads.max(1).div_ceil(columns);
                (columns, view::tile_row_height(r[3], rows))
            })
            .unwrap_or((2, view::tile_row_height(0.0, 1)));
        return view::tiles_page(s, p, chat, id, columns, row_h);
    }
    let room = !s.narrow() && cx.layout_with("panel", |r| r[2] >= BESIDE_MIN_ROOM).unwrap_or(false);
    let page = crate::view::session_page(s, p, id);
    match chat {
        Some(chat) if room => view::beside(s, p, chat, id, page),
        _ => page,
    }
}

fn chat_beside<'a>(s: &'a App, id: &str) -> Option<&'a Chat> {
    let st = s.project_chat();
    if st.chats.is_empty() {
        return None;
    }
    st.chat_with(id).or_else(|| {
        let info = s.sessions.iter().find(|info| &*info.id == id)?;
        let project = opencode_feature_projects::project_for_session(s, info)?;
        st.chat_of(&project.id, &project.directory)
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn seed_tiles_scene(s: &mut App) {
    use opencode_feature_project_chat::{Chat, Load, State, Status, Thread, Tiles};
    let Some(project) = s.projects.iter().find(|p| p.name == "lumen").cloned().or_else(|| s.projects.first().cloned()) else {
        return;
    };
    let project_id = project.id.clone();
    let chat_session = s
        .sessions
        .iter()
        .find(|info| info.parent.is_none() && info.project.as_str() == project_id)
        .map(|info| info.id.to_string())
        .unwrap_or_else(|| "ses_fx0001aaaaaaaaaaaaaaaaaa".to_owned());
    let thread_session = |index: usize| {
        s.sessions
            .iter()
            .filter(|info| info.project.as_str() == project_id && info.id.as_str() != chat_session)
            .nth(index)
            .map(|info| info.id.to_string())
    };
    let thread = |id: &str, title: &str, status: Status, archived: bool, session: Option<String>, summary: &str| Thread {
        id: id.to_owned(),
        title: title.to_owned(),
        status,
        archived,
        session,
        summary: summary.to_owned(),
    };
    let threads = vec![
        thread("thr_review", "Review the reconnect change", Status::Waiting, false, thread_session(0), "Ready for review."),
        thread("thr_titles", "Sidebar shows stale session titles", Status::Working, false, thread_session(1), "Updating the sidebar cache and running the fixture suite."),
        thread("thr_docs", "Document the thread workflow", Status::Queued, false, None, ""),
        thread("thr_shortcuts", "Add keyboard shortcuts to the command palette", Status::Done, false, thread_session(2), "Shortcuts added to the palette and help panel."),
        thread("thr_flaky", "Investigate the flaky reconnect test", Status::Failed, false, None, "Could not reproduce the timeout: the test server did not start in time."),
        thread("thr_cache", "Drop the unused tile cache eviction path", Status::Stopped, false, None, "Stopped."),
        thread("thr_scroll", "Profile scroll jank in long transcripts", Status::Done, false, thread_session(3), "Scroll jank came from duplicate layout passes."),
        thread("thr_audit", "Audit the settings migration", Status::Done, true, thread_session(4), "Migration audited and documented."),
    ];
    let chat = Chat {
        id: project_id.clone(),
        name: project.name.clone(),
        directory: project.directory.clone(),
        brief: "Keep changes small and leave the reconnect tests green.".to_owned(),
        session: chat_session.clone(),
        limit: 3,
        threads,
    };
    *s.project_chat_mut() = State {
        server: Some(s.active_server()),
        load: Load::Loaded,
        chats: vec![chat],
        tiles: Tiles::Open { chat: project_id },
        ..State::default()
    };
    *s.route = Route::here(chat_session);
}

#[cfg(not(target_arch = "wasm32"))]
rune_register::register!(crate::scenes::SCENE_LIST: crate::scenes::Scene = [("project-chat-tiles", seed_tiles_scene)]);

#[cfg(all(not(target_arch = "wasm32"), feature = "stories"))]
mod story {
    use opencode_feature_project_chat::{ProjectChatHost as _, view};
    use rune::{El, Play, col};

    use super::seed_tiles_scene;
    use crate::palette::Pal;
    use crate::stories::{Story, Trigger, replay, stage};
    use crate::{App, Route};

    const KEYS: &[Trigger] = &[replay(reset)];

    fn reset(s: &mut App, _: &mut Play<App>) {
        seed_tiles_scene(s);
    }

    fn story_view(s: &App, p: &Pal) -> El {
        let id = match &*s.route {
            Route::Session { id, .. } => id.clone(),
            Route::Home | Route::Automations | Route::Draft(_) => String::new(),
        };
        let body = match s.project_chat().chat_with(&id) {
            Some(chat) => {
                let rows = chat.threads.len().max(1).div_ceil(3);
                view::tiles_page(s, p, chat, &id, 3, view::tile_row_height(760.0, rows))
            }
            None => col(),
        };
        col()
            .key("story-project-chat-tiles")
            .w_full()
            .max_w(1040.0)
            .h_full()
            .max_h(760.0)
            .radius(10.0)
            .fill(p.bg_base)
            .box_shadow(Pal::ring_out(p.ring))
            .clip_soft(0.0)
            .child(body)
    }

    rune_register::register!(crate::stories::STORY_LIST: Story = [
        Story { path: "Projects/Project chat tiles", scene: |s| stage(s, story_view), knobs: &[], keys: KEYS, variants: &[] },
    ]);
}

pub struct ProjectChatFeature;

impl Feature<App> for ProjectChatFeature {
    fn id(&self) -> &'static str {
        "feature.project-chat"
    }

    fn register(&self, builder: &mut KernelBuilder<App>) {
        builder.register_slot(&PROJECT_CHAT);
        builder.register_slot(&TILE_LOADS);
        builder.schedule(crate::tick::stage::REACT_SHELL, "project_chat.poll", |s, now, tx| {
            opencode_feature_project_chat::poll(s, now, tx)
        });
    }
}
