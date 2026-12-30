//! Desktop host adapter for `opencode-feature-project-chat` (`features/project-chat`).
//!
//! The shell calls in from few places, a line or two each: Home's project rows, menu and sessions
//! column, the session page, the project's settings and the SSE dispatch.

use opencode_feature_project_chat::view::{self, BESIDE_MIN_ROOM};
use opencode_feature_project_chat::{Chat, Job, ProjectChatHost, Session, State, Status};
use opencode_kernel::{Feature, KernelBuilder, Slot};
use opencode_kit::model::Project;
use rune::{Cx, El, Tx};
use session_view::palette::Pal;

use crate::plugin_host::services::session::owners;
use crate::{App, Route};

pub(crate) use opencode_feature_project_chat::{CHANGED_EVENT, changed, open_chat};

static PROJECT_CHAT: Slot<State> = Slot::new();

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
    let room = !s.narrow() && cx.layout_with("panel", |r| r[2] >= BESIDE_MIN_ROOM).unwrap_or(false);
    let page = crate::view::session_page(s, p, id);
    match chat_beside(s, id) {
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

pub struct ProjectChatFeature;

impl Feature<App> for ProjectChatFeature {
    fn id(&self) -> &'static str {
        "feature.project-chat"
    }

    fn register(&self, builder: &mut KernelBuilder<App>) {
        builder.register_slot(&PROJECT_CHAT);
        builder.schedule(crate::tick::stage::REACT_SHELL, "project_chat.poll", |s, now, tx| {
            opencode_feature_project_chat::poll(s, now, tx)
        });
    }
}
