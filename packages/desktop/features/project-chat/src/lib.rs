//! A project's chat and its threads: one ongoing chat per project whose agent hands work to threads,
//! each a session of its own (`packages/core/src/plugin/project-chat.ts`).
//!
//! They show where the project already does: [`view::home_section`] on its Home, [`view::beside`]
//! next to its sessions, [`view::settings_section`] in its settings.

#![forbid(unsafe_code)]

mod model;
mod request;
mod tiles;
pub mod view;

use opencode_kit::servers::ServerKey;
use opencode_ui::palette::Pal;
use rune::{El, Icon, TextEdit, Tx};

pub use model::{Chat, Status, Thread};
pub use request::{Change, Failure, Job, Reply, execute};
pub use tiles::Tiles;

/// The SSE event the server sends when a project or one of its threads changes.
pub const CHANGED_EVENT: &str = "rpc.opencode.project-chat.changed";

/// Seconds before a failed read is tried again: a server that just started has not loaded its plugins yet.
const RETRY_S: f64 = 3.0;
/// Failures in a row after which only Home, or a change on the server, reads again.
const HIDDEN_TRIES: u8 = 5;

pub static ICON: Icon = Icon {
    name: "project-chat",
    view: 16.0,
    body: r#"<path d="M2.5 2.5H13.5V8.5H7L4.5 11V8.5H2.5V2.5Z" stroke="currentColor" stroke-linejoin="round"/><path d="M8.5 11H13.5M8.5 13.5H11.5" stroke="currentColor" stroke-linecap="round"/>"#,
};

/// The tile grid toggle beside the thread list.
pub static TILES_ICON: Icon = Icon {
    name: "project-chat-tiles",
    view: 16.0,
    body: r#"<rect x="2" y="2" width="5" height="5" rx="1" stroke="currentColor"/><rect x="9" y="2" width="5" height="5" rx="1" stroke="currentColor"/><rect x="2" y="9" width="5" height="5" rx="1" stroke="currentColor"/><rect x="9" y="9" width="5" height="5" rx="1" stroke="currentColor"/>"#,
};

/// The read of the active server's chats.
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

/// The project settings' edit of the brief.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Edit {
    #[default]
    Closed,
    Brief { id: String },
    /// Asks before the chat is forgotten.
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
    /// The server the rest of this state came from.
    pub server: Option<ServerKey>,
    pub load: Load,
    pub chats: Vec<Chat>,
    /// The folder whose chat is being opened.
    pub opening: Option<String>,
    pub edit: Edit,
    pub write: Write,
    pub brief: TextEdit,
    /// Whether the thread lists show every finished thread.
    pub all_threads: bool,
    /// Whether the thread lists also show archived threads.
    pub show_archived: bool,
    /// Whether the threads are shown as a list or in the tiled view.
    pub tiles: Tiles,
}

impl State {
    /// The chat of the project `id` at `directory`.
    pub fn chat_of(&self, id: &str, directory: &str) -> Option<&Chat> {
        self.chats.iter().find(|c| c.id == id).or_else(|| self.chats.iter().find(|c| opencode_kit::path::same(&c.directory, directory)))
    }

    /// The chat `session` is, or is a thread of.
    pub fn chat_with(&self, session: &str) -> Option<&Chat> {
        self.chats.iter().find(|c| c.holds(session))
    }

    /// Whether the tiled view is open for the project chat `chat`.
    pub fn tiles_open_for(&self, chat: &str) -> bool {
        tiles::is_open_for(self, chat)
    }
}

/// One of the project's own sessions, for the list beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub title: String,
}

/// Object-safe host boundary implemented in `apps/desktop/src/surfaces/project_chat.rs`.
pub trait ProjectChatHost: opencode_kernel::AppEnv + opencode_kernel::AppFeedback + opencode_kernel::AppOverlays {
    fn project_chat(&self) -> &State;
    fn project_chat_untracked(&self) -> &State;
    fn project_chat_mut(&mut self) -> &mut State;
    fn active_server(&self) -> ServerKey;
    /// Whether the active server answers requests.
    fn connected(&self) -> bool;
    fn on_home(&self) -> bool;
    /// Runs `job` against the active server and hands its [`Reply`] to [`apply`].
    fn spawn_job(&mut self, job: Job);
    fn open_session(&mut self, id: &str, tx: &mut Tx);
    fn new_session(&mut self, directory: &str, tx: &mut Tx);
    /// The newest sessions of `chat`'s project that are neither the chat nor its threads.
    fn sessions(&self, chat: &Chat) -> Vec<Session>;
    /// The live read-only session timeline for a thread's session, when its transcript is loaded.
    fn live_session_view(&self, session: &str, p: &Pal, content_w: f32) -> Option<El>;
    /// Starts and keeps the reads for the tiled view's thread sessions.
    fn load_tiles(&mut self, tx: &mut Tx);
    /// Marks each thread's session as one wherever sessions are listed.
    fn mark_threads(&mut self, before: &[Chat]);
}

/// Notes a change the server announced. The next [`poll`] reads it.
pub fn changed(s: &mut dyn ProjectChatHost) -> bool {
    step(&mut s.project_chat_mut().load, LoadEvent::Changed);
    true
}

pub fn poll(s: &mut dyn ProjectChatHost, now: f64, tx: &mut Tx) -> bool {
    let mut redraw = false;
    let server = s.active_server();
    // Each write marks the tracked state as changed, so look before touching it.
    if s.project_chat_untracked().server.as_ref() != Some(&server) {
        *s.project_chat_mut() = State { server: Some(server), ..State::default() };
        redraw = true;
    }
    s.load_tiles(tx);
    if !s.connected() {
        return redraw;
    }
    let shown = s.on_home();
    let mut load = s.project_chat_untracked().load.clone();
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
        Reply::Listed(Ok(chats)) => {
            let st = s.project_chat_mut();
            let before = std::mem::replace(&mut st.chats, chats);
            step(&mut st.load, LoadEvent::Read);
            s.mark_threads(&before);
            reconcile_tiles(s);
        }
        Reply::Listed(Err(Failure::Unsupported)) => {
            let st = s.project_chat_mut();
            let before = std::mem::take(&mut st.chats);
            step(&mut st.load, LoadEvent::Unsupported);
            s.mark_threads(&before);
            reconcile_tiles(s);
        }
        Reply::Listed(Err(Failure::Said(message))) => {
            step(&mut s.project_chat_mut().load, LoadEvent::Failed { now, message: &message });
        }
        Reply::Opened(Ok(chat)) => {
            let session = chat.session.clone();
            let st = s.project_chat_mut();
            // The user may have gone elsewhere while the server made it.
            let wanted = st.opening.take().is_some();
            match st.chats.iter_mut().find(|c| c.id == chat.id) {
                Some(known) => *known = chat,
                None => st.chats.insert(0, chat),
            }
            if wanted {
                s.open_session(&session, tx);
            }
        }
        Reply::Opened(Err(failure)) => {
            s.project_chat_mut().opening = None;
            let message = failure.message();
            s.toast_fail(opencode_i18n::t!("rune.projectChat.openFailed").to_owned(), message);
        }
        Reply::Wrote(Ok(())) => {
            let st = s.project_chat_mut();
            st.write = Write::Idle;
            st.edit = Edit::Closed;
            step(&mut st.load, LoadEvent::Changed);
        }
        Reply::Wrote(Err(failure)) => {
            s.project_chat_mut().write = Write::Failed(failure.message());
        }
        Reply::Stopped(Ok(())) => {
            step(&mut s.project_chat_mut().load, LoadEvent::Changed);
        }
        Reply::Stopped(Err(failure)) => {
            let message = failure.message();
            s.toast_fail(opencode_i18n::t!("rune.projectChat.stopFailed").to_owned(), message);
        }
        Reply::Unarchived(Ok(())) => {
            step(&mut s.project_chat_mut().load, LoadEvent::Changed);
        }
        Reply::Unarchived(Err(failure)) => {
            let message = failure.message();
            s.toast_fail(opencode_i18n::t!("rune.projectChat.unarchiveFailed").to_owned(), message);
        }
    }
    tx.instant();
}

/// Opens the chat of the project at `directory`. The server makes it the first time, and again if
/// its session was deleted.
/// Opens the tiled view of `chat` while `session` stays the routed session.
pub fn toggle_tiles(s: &mut dyn ProjectChatHost, chat: &str, tx: &mut Tx) {
    let effects = tiles::step(&mut s.project_chat_mut().tiles, tiles::Event::Toggle { chat: chat.to_owned() });
    apply_tiles(s, effects, tx);
}

/// Opens the project chat session and shows its threads tiled.
pub fn open_chat_tiles(s: &mut dyn ProjectChatHost, chat: &str, session: &str, tx: &mut Tx) {
    let effects = tiles::step(
        &mut s.project_chat_mut().tiles,
        tiles::Event::OpenChat { chat: chat.to_owned(), session: session.to_owned() },
    );
    apply_tiles(s, effects, tx);
}

/// Closes the tiled view, back to the session's page and thread list.
pub fn leave_tiles(s: &mut dyn ProjectChatHost, tx: &mut Tx) {
    let effects = tiles::step(&mut s.project_chat_mut().tiles, tiles::Event::Leave);
    apply_tiles(s, effects, tx);
}

/// Opens a thread's session, closing the tiled view.
pub fn open_thread(s: &mut dyn ProjectChatHost, session: &str, tx: &mut Tx) {
    let effects = tiles::step(&mut s.project_chat_mut().tiles, tiles::Event::OpenThread { session: session.to_owned() });
    apply_tiles(s, effects, tx);
}

fn apply_tiles(s: &mut dyn ProjectChatHost, effects: tiles::Effects, tx: &mut Tx) {
    if let Some(session) = effects.open {
        s.open_session(&session, tx);
    }
    if effects.redraw {
        tx.instant();
    }
}

/// Closes the tiled view when its chat is gone from the server's list.
fn reconcile_tiles(s: &mut dyn ProjectChatHost) {
    let open = match &s.project_chat().tiles {
        Tiles::Open { chat } => !s.project_chat().chats.iter().any(|c| c.id == *chat),
        Tiles::List => false,
    };
    if open {
        tiles::step(&mut s.project_chat_mut().tiles, tiles::Event::Leave);
    }
}

pub fn open_chat(s: &mut dyn ProjectChatHost, directory: &str, tx: &mut Tx) {
    if s.project_chat().opening.is_some() {
        return;
    }
    s.project_chat_mut().opening = Some(directory.to_owned());
    s.spawn_job(Job::Open { directory: directory.to_owned() });
    tx.instant();
}

fn show(s: &mut dyn ProjectChatHost, edit: Edit, tx: &mut Tx) {
    let st = s.project_chat_mut();
    if st.write == Write::Sending {
        return;
    }
    if let Edit::Brief { id } = &edit
        && let Some(brief) = st.chats.iter().find(|c| c.id == *id).map(|c| c.brief.clone())
    {
        st.brief.replace_text(&brief);
        st.brief.focused = true;
    }
    st.edit = edit;
    st.write = Write::Idle;
    tx.instant();
}

fn submit(s: &mut dyn ProjectChatHost, tx: &mut Tx) {
    let st = s.project_chat();
    let job = match &st.edit {
        Edit::Brief { id } => Job::Update { id: id.clone(), change: Change::Brief(st.brief.text.trim().to_owned()) },
        Edit::Remove { id } => Job::Remove { id: id.clone() },
        Edit::Closed => return,
    };
    send(s, job, tx);
}

fn send(s: &mut dyn ProjectChatHost, job: Job, tx: &mut Tx) {
    if s.project_chat().write == Write::Sending {
        return;
    }
    s.project_chat_mut().write = Write::Sending;
    s.spawn_job(job);
    tx.instant();
}
