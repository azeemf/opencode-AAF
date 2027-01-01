//! Requests to the server's `opencode.project-chat` RPC.

use opencode_kit::client::Server;
use opencode_kit::wire_error::{WireError, WireKind};
use serde_json::{Value, json};

use super::Chat;

#[derive(Clone, Debug)]
pub enum Job {
    List,
    Open { directory: String },
    Update { id: String, change: Change },
    Remove { id: String },
    Stop { id: String, thread: String },
    Unarchive { id: String, thread: String },
}

#[derive(Clone, Debug)]
pub enum Change {
    Brief(String),
    Limit(u64),
}

#[derive(Clone, Debug)]
pub enum Failure {
    /// The server is older than project chats.
    Unsupported,
    Said(String),
}

impl Failure {
    pub fn message(self) -> String {
        match self {
            Self::Unsupported => opencode_i18n::t!("rune.projectChat.unsupported").to_owned(),
            Self::Said(message) => message,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Reply {
    Listed(Result<Vec<Chat>, Failure>),
    Opened(Result<Chat, Failure>),
    Wrote(Result<(), Failure>),
    Stopped(Result<(), Failure>),
    Unarchived(Result<(), Failure>),
}

/// No location is named, so the server answers from its own default folder. Chats belong to the
/// server, and naming a folder would start that folder's tools only to read a list.
async fn call(server: &Server, method: &str, input: Value) -> Result<Value, Failure> {
    let path = format!("/api/rpc/opencode.project-chat/{method}");
    match server.write("POST", &path, Some(json!({ "input": input }))).await {
        Ok(mut value) => Ok(value["output"].take()),
        Err(error) if matches!(error.kind, WireKind::Status { status: 404 | 405 | 501, .. }) => Err(Failure::Unsupported),
        Err(error) => Err(Failure::Said(said(&error))),
    }
}

fn said(error: &WireError) -> String {
    error.to_string()
}

pub async fn execute(server: &Server, job: Job) -> Reply {
    match job {
        Job::List => Reply::Listed(
            call(server, "list", json!({}))
                .await
                .map(|value| value.as_array().map(|rows| rows.iter().filter_map(Chat::parse).collect()).unwrap_or_default()),
        ),
        Job::Open { directory } => Reply::Opened(call(server, "open", json!({ "directory": directory })).await.and_then(|value| {
            Chat::parse(&value).ok_or_else(|| Failure::Said(opencode_i18n::t!("rune.projectChat.openFailed").to_owned()))
        })),
        Job::Update { id, change } => {
            let input = match change {
                Change::Brief(brief) => json!({ "id": id, "brief": brief }),
                Change::Limit(limit) => json!({ "id": id, "limit": limit }),
            };
            Reply::Wrote(call(server, "update", input).await.map(drop))
        }
        Job::Remove { id } => Reply::Wrote(call(server, "remove", json!({ "id": id })).await.map(drop)),
        Job::Stop { id, thread } => {
            Reply::Stopped(call(server, "stop", json!({ "id": id, "threadID": thread })).await.map(drop))
        }
        Job::Unarchive { id, thread } => {
            Reply::Unarchived(call(server, "unarchive", json!({ "id": id, "threadID": thread })).await.map(drop))
        }
    }
}
