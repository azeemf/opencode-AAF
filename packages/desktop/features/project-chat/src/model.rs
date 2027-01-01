//! What the server's `opencode.project-chat` RPC answers with (`packages/schema/src/project-chat.ts`).

use serde_json::Value;

/// Where one thread stands. The order is the order the thread list groups them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Working,
    Queued,
    Failed,
    Stopped,
    Done,
}

impl Status {
    pub const ALL: [Self; 6] = [Self::Waiting, Self::Working, Self::Queued, Self::Failed, Self::Stopped, Self::Done];

    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "waiting" => Self::Waiting,
            "working" => Self::Working,
            "queued" => Self::Queued,
            "failed" => Self::Failed,
            "stopped" => Self::Stopped,
            "done" => Self::Done,
            _ => return None,
        })
    }

    /// Whether the thread can still be stopped.
    pub fn is_open(self) -> bool {
        matches!(self, Self::Waiting | Self::Working | Self::Queued)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub status: Status,
    /// Put away after it finished. Archived threads keep their status and stay readable.
    pub archived: bool,
    /// None while the thread waits in the queue.
    pub session: Option<String>,
    pub summary: String,
}

/// A project's chat and the threads it started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    /// The project's own ID.
    pub id: String,
    pub name: String,
    pub directory: String,
    pub brief: String,
    /// The session that holds the project's chat.
    pub session: String,
    /// How many threads may work at once.
    pub limit: u64,
    pub threads: Vec<Thread>,
}

impl Chat {
    pub fn parse(value: &Value) -> Option<Self> {
        Some(Self {
            id: text(value, "id")?,
            name: text(value, "name")?,
            directory: text(value, "directory")?,
            brief: text(value, "brief").unwrap_or_default(),
            session: text(value, "sessionID")?,
            limit: value["limit"].as_u64()?,
            threads: value["threads"].as_array()?.iter().filter_map(Thread::parse).collect(),
        })
    }

    /// Whether `session` is this chat or one of its threads.
    pub fn holds(&self, session: &str) -> bool {
        self.session == session || self.threads.iter().any(|t| t.session.as_deref() == Some(session))
    }

    /// The threads in the active list and counts.
    pub fn active(&self) -> impl Iterator<Item = &Thread> {
        self.threads.iter().filter(|t| !t.archived)
    }

    /// The threads put away.
    pub fn archived(&self) -> impl Iterator<Item = &Thread> {
        self.threads.iter().filter(|t| t.archived)
    }

    /// How many active threads have `status`. Archived threads are not counted.
    pub fn count(&self, status: Status) -> usize {
        self.active().filter(|t| t.status == status).count()
    }
}

impl Thread {
    fn parse(value: &Value) -> Option<Self> {
        Some(Self {
            id: text(value, "id")?,
            title: text(value, "title")?,
            status: Status::parse(value["status"].as_str()?)?,
            archived: value["archived"].as_bool().unwrap_or(false),
            session: text(value, "sessionID"),
            summary: text(value, "summary").unwrap_or_default(),
        })
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_owned)
}
