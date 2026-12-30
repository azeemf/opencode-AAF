//! Desktop host adapter for `opencode-feature-project-chat` (`features/project-chat`).
//!
//! The shell calls in from few places, one line each: the navigation's buttons, Home's page, the
//! session page and the SSE dispatch.

use opencode_feature_project_chat::view::BESIDE_MIN_ROOM;
use opencode_feature_project_chat::{Job, ProjectChatHost, State};
use opencode_kernel::{CommandEntry, Feature, KernelBuilder, Slot};
use rune::{Cx, El, Tx};
use session_view::palette::Pal;

use crate::{App, Route};

pub(crate) use opencode_feature_project_chat::{CHANGED_EVENT, ICON, changed, leave_to_home};

static PROJECT_CHAT: Slot<State> = Slot::new();

/// Folders the new project form offers.
const FOLDERS: usize = 8;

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

    fn show_home(&mut self, tx: &mut Tx) {
        self.open_home(tx);
    }

    fn open_session(&mut self, id: &str, tx: &mut Tx) {
        self.open(id, tx);
    }

    fn folders(&self) -> Vec<String> {
        let mut folders: Vec<String> = Vec::new();
        let last = self.last_used_project().map(|p| p.directory.as_str());
        let known = self.projects.iter().map(|p| p.directory.as_str());
        for directory in last.into_iter().chain(known).chain([self.draft_dir()]) {
            if !directory.is_empty() && !folders.iter().any(|f| f == directory) {
                folders.push(directory.to_owned());
            }
        }
        folders.truncate(FOLDERS);
        folders
    }

    fn tilde(&self, directory: &str) -> String {
        App::tilde(self, crate::servers::runtime::active(self), directory)
    }

    fn collapsed_sidebar_slot(&self) -> El {
        crate::view::sidebar::collapsed_slot(self)
    }

    fn header_window_drag(&self) -> bool {
        crate::view::chrome().sidebar_header()
    }
}

pub(crate) fn toggle(s: &mut App, tx: &mut Tx) {
    s.close_settings();
    opencode_feature_project_chat::toggle(s, tx);
}

/// Whether the page is what the window shows. The route is read untracked, as the navigation's own
/// stamps read it, so switching sessions rebuilds none of it.
pub(crate) fn shown(s: &App) -> bool {
    s.project_chat().page_open && *rune::Tracked::untracked(&s.route) == Route::Home && !s.settings_open()
}

pub(crate) fn page(s: &App, p: &Pal, panel_w: f32) -> El {
    opencode_feature_project_chat::view::page(s, p, panel_w)
}

/// `id`'s session page, with its project's threads beside it where the page's panel has room.
/// Asks the layout only whether it has, so a resize rebuilds nothing until that changes.
pub(crate) fn session_page(s: &App, p: &Pal, id: &str, cx: &mut Cx<App>) -> El {
    let room = !s.narrow() && cx.layout_with("panel", |r| r[2] >= BESIDE_MIN_ROOM).unwrap_or(false);
    let page = crate::view::session_page(s, p, id);
    if room { opencode_feature_project_chat::view::beside(s, p, id, page) } else { page }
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
        builder.add_command(
            CommandEntry::<App>::from_key(
                "projectChat.open",
                opencode_i18n::key!("rune.projectChat.title"),
                crate::commands::order::PROJECT_CHAT,
                toggle,
            )
            .section("view"),
        );
    }
}
