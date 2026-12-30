//! Project chats: one ongoing chat per project whose agent hands work to threads, each a session of
//! its own (`packages/core/src/plugin/project-chat.ts`).
//!
//! [`view::page`] lists the active server's projects over Home, and [`view::beside`] keeps a
//! project's threads next to its chat and next to each thread. The page is Home's, not a route of
//! its own, so the shell's many `match`es on `Route` stay as upstream has them.

#![forbid(unsafe_code)]

mod model;
mod request;
pub mod view;

use opencode_kit::servers::ServerKey;
use rune::{Icon, TextEdit, Tx};

pub use model::{Project, Status, Thread};
pub use request::{Failure, Job, Reply, execute};

/// The SSE event the server sends when a project or one of its threads changes.
pub const CHANGED_EVENT: &str = "rpc.opencode.project-chat.changed";

/// Seconds before a failed read is tried again: a server that just started has not loaded its plugins yet.
const RETRY_S: f64 = 3.0;
/// Failures in a row after which only an open page, or a change on the server, reads again.
const HIDDEN_TRIES: u8 = 5;

pub static ICON: Icon = Icon {
    name: "project-chat",
    view: 16.0,
    body: r#"<path d="M2.5 2.5H13.5V8.5H7L4.5 11V8.5H2.5V2.5Z" stroke="currentColor" stroke-linejoin="round"/><path d="M8.5 11H13.5M8.5 13.5H11.5" stroke="currentColor" stroke-linecap="round"/>"#,
};

/// The read of the active server's projects.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load {
    #[default]
    Idle,
    Reading,
    /// Reading again after `tries` failures in a row.
    Retrying { tries: u8 },
    /// A change arrived during the read, so its answer may already be old.
    ReadingStale,
    Loaded,
    /// `tries` counts the failures in a row.
    Failed { at: f64, tries: u8, message: String },
    /// The server has no project chats.
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum LoadEvent<'a> {
    Tick { now: f64, shown: bool },
    Changed,
    Read,
    Failed { now: f64, message: &'a str },
    Unsupported,
}

/// Returns whether to start a read.
fn step(load: &mut Load, event: LoadEvent<'_>) -> bool {
    let tries = match load {
        Load::Failed { tries, .. } | Load::Retrying { tries } => *tries,
        Load::Idle | Load::Reading | Load::ReadingStale | Load::Loaded | Load::Unsupported => 0,
    };
    let (next, read) = match (&*load, event) {
        (Load::Idle, LoadEvent::Tick { .. }) => (Load::Reading, true),
        (Load::Failed { at, tries, .. }, LoadEvent::Tick { now, shown })
            if now - at >= RETRY_S && (shown || *tries < HIDDEN_TRIES) =>
        {
            (Load::Retrying { tries: *tries }, true)
        }
        (_, LoadEvent::Tick { .. }) => return false,
        (Load::Reading | Load::Retrying { .. } | Load::ReadingStale, LoadEvent::Changed) => (Load::ReadingStale, false),
        (_, LoadEvent::Changed) | (Load::ReadingStale, LoadEvent::Read) => (Load::Idle, false),
        (_, LoadEvent::Read) => (Load::Loaded, false),
        (_, LoadEvent::Failed { now, message }) => {
            (Load::Failed { at: now, tries: tries.saturating_add(1), message: message.to_owned() }, false)
        },
        (_, LoadEvent::Unsupported) => (Load::Unsupported, false),
    };
    *load = next;
    read
}

/// What the page's right side shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    /// The selected project, or the first.
    #[default]
    Project,
    New { directory: String },
    Edit { id: String },
    /// Asks before the project is forgotten.
    Remove { id: String },
}

/// The one write that may be in flight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Write {
    #[default]
    Idle,
    Sending,
    Failed(String),
}

#[derive(Default)]
pub struct State {
    pub page_open: bool,
    /// The server the rest of this state came from.
    pub server: Option<ServerKey>,
    pub load: Load,
    pub projects: Vec<Project>,
    pub selected: Option<String>,
    pub pane: Pane,
    pub write: Write,
    pub name: TextEdit,
    pub brief: TextEdit,
}

impl State {
    pub fn shown_project(&self) -> Option<&Project> {
        self.selected
            .as_ref()
            .and_then(|id| self.projects.iter().find(|p| p.id == *id))
            .or_else(|| self.projects.first())
    }

    pub fn project_of(&self, session: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.holds(session))
    }
}

/// Object-safe host boundary implemented in `apps/desktop/src/surfaces/project_chat.rs`.
pub trait ProjectChatHost: opencode_kernel::AppEnv + opencode_kernel::AppFeedback + opencode_kernel::AppOverlays {
    fn project_chat(&self) -> &State;
    fn project_chat_untracked(&self) -> &State;
    fn project_chat_mut(&mut self) -> &mut State;
    fn active_server(&self) -> ServerKey;
    /// Whether the active server answers requests.
    fn connected(&self) -> bool;
    /// Runs `job` against the active server and hands its [`Reply`] to [`apply`].
    fn spawn_job(&mut self, job: Job);
    fn on_home(&self) -> bool;
    /// Shows Home, which the page draws over.
    fn show_home(&mut self, tx: &mut Tx);
    fn open_session(&mut self, id: &str, tx: &mut Tx);
    /// Folders to offer for a new project, the likeliest first.
    fn folders(&self) -> Vec<String>;
    fn tilde(&self, directory: &str) -> String;
    fn collapsed_sidebar_slot(&self) -> rune::El;
    fn header_window_drag(&self) -> bool;
}

/// Whether the page is what the window shows. The caller checks for Settings.
pub fn page_shown(s: &dyn ProjectChatHost) -> bool {
    s.project_chat().page_open && s.on_home()
}

/// Opens the page, or goes back to Home from it.
pub fn toggle(s: &mut dyn ProjectChatHost, tx: &mut Tx) {
    let open = !page_shown(s);
    s.show_home(tx);
    let st = s.project_chat_mut();
    st.page_open = open;
    // Another window may have changed the projects while this one had no reason to read them.
    if open && matches!(st.load, Load::Unsupported) {
        st.load = Load::Idle;
    }
    tx.instant();
}

/// Home's own button leaves the page for Home. Returns whether it did.
pub fn leave_to_home(s: &mut dyn ProjectChatHost, tx: &mut Tx) -> bool {
    if !page_shown(s) {
        return false;
    }
    s.project_chat_mut().page_open = false;
    tx.instant();
    true
}

/// Notes a change the server announced. The next [`poll`] reads it.
pub fn changed(s: &mut dyn ProjectChatHost) -> bool {
    step(&mut s.project_chat_mut().load, LoadEvent::Changed);
    true
}

pub fn poll(s: &mut dyn ProjectChatHost, now: f64, tx: &mut Tx) -> bool {
    let mut redraw = false;
    let on_home = s.on_home();
    let server = s.active_server();
    // Each write marks the tracked state as changed, so look before touching it.
    if s.project_chat_untracked().server.as_ref() != Some(&server) {
        let st = s.project_chat_mut();
        *st = State { page_open: st.page_open, server: Some(server), ..State::default() };
        redraw = true;
    }
    if s.project_chat_untracked().page_open && !on_home {
        s.project_chat_mut().page_open = false;
        redraw = true;
    }
    if !s.connected() {
        return redraw;
    }
    let st = s.project_chat_untracked();
    let shown = st.page_open;
    let mut load = st.load.clone();
    if step(&mut load, LoadEvent::Tick { now, shown }) {
        s.project_chat_mut().load = load;
        s.spawn_job(Job::List);
        return true;
    }
    if let Load::Failed { at, tries, .. } = &load
        && (shown || *tries < HIDDEN_TRIES)
    {
        tx.wake_after(std::time::Duration::from_secs_f64((at + RETRY_S - now).max(0.05)));
    }
    redraw
}

pub fn apply(s: &mut dyn ProjectChatHost, reply: Reply, tx: &mut Tx) {
    let now = s.clock();
    match reply {
        Reply::Listed(Ok(projects)) => {
            let st = s.project_chat_mut();
            st.projects = projects;
            step(&mut st.load, LoadEvent::Read);
        }
        Reply::Listed(Err(Failure::Unsupported)) => {
            let st = s.project_chat_mut();
            st.projects.clear();
            step(&mut st.load, LoadEvent::Unsupported);
        }
        Reply::Listed(Err(Failure::Said(message))) => {
            step(&mut s.project_chat_mut().load, LoadEvent::Failed { now, message: &message });
        }
        Reply::Created(Ok(project)) => {
            let session = project.session.clone();
            let st = s.project_chat_mut();
            st.write = Write::Idle;
            st.pane = Pane::Project;
            st.selected = Some(project.id.clone());
            st.projects.insert(0, project);
            // Straight into the chat, whose composer is where the work starts.
            s.open_session(&session, tx);
        }
        Reply::Wrote(Ok(())) => {
            let st = s.project_chat_mut();
            st.write = Write::Idle;
            st.pane = Pane::Project;
            step(&mut st.load, LoadEvent::Changed);
        }
        Reply::Stopped(Ok(())) => {
            step(&mut s.project_chat_mut().load, LoadEvent::Changed);
        }
        Reply::Stopped(Err(failure)) => {
            let message = failure.message();
            s.toast_fail(opencode_i18n::t!("rune.projectChat.stopFailed").to_owned(), message);
        }
        Reply::Created(Err(failure)) | Reply::Wrote(Err(failure)) => {
            s.project_chat_mut().write = Write::Failed(failure.message());
        }
    }
    tx.instant();
}

fn select(s: &mut dyn ProjectChatHost, id: &str, tx: &mut Tx) {
    let st = s.project_chat_mut();
    st.selected = Some(id.to_owned());
    show(st, Pane::Project);
    tx.instant();
}

fn show(st: &mut State, pane: Pane) {
    st.pane = pane;
    if st.write != Write::Sending {
        st.write = Write::Idle;
    }
}

fn start_new(s: &mut dyn ProjectChatHost, tx: &mut Tx) {
    let directory = s.folders().into_iter().next().unwrap_or_default();
    let st = s.project_chat_mut();
    st.name.replace_text("");
    st.brief.replace_text("");
    st.name.focused = true;
    show(st, Pane::New { directory });
    tx.instant();
}

fn start_edit(s: &mut dyn ProjectChatHost, id: &str, tx: &mut Tx) {
    let st = s.project_chat_mut();
    let Some(project) = st.projects.iter().find(|p| p.id == id).cloned() else { return };
    st.name.replace_text(&project.name);
    st.brief.replace_text(&project.brief);
    show(st, Pane::Edit { id: project.id });
    tx.instant();
}

fn cancel(s: &mut dyn ProjectChatHost, tx: &mut Tx) {
    show(s.project_chat_mut(), Pane::Project);
    tx.instant();
}

fn submit(s: &mut dyn ProjectChatHost, tx: &mut Tx) {
    let st = s.project_chat();
    let name = st.name.text.trim().to_owned();
    let brief = st.brief.text.trim().to_owned();
    if st.write == Write::Sending {
        return;
    }
    let job = match &st.pane {
        Pane::New { directory } if !name.is_empty() && !directory.is_empty() => {
            Job::Create { name, directory: directory.clone(), brief }
        }
        Pane::Edit { id } if !name.is_empty() => Job::Update { id: id.clone(), name, brief },
        Pane::Remove { id } => Job::Remove { id: id.clone() },
        Pane::New { .. } | Pane::Edit { .. } | Pane::Project => return,
    };
    s.project_chat_mut().write = Write::Sending;
    s.spawn_job(job);
    tx.instant();
}
