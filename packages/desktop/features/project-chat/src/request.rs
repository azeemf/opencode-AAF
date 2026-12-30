//! Requests to the server's `opencode.project-chat` RPC.

use opencode_kit::client::Server;
use opencode_kit::wire_error::{WireError, WireKind};
use serde_json::{Value, json};

use super::Project;

#[derive(Clone, Debug)]
pub enum Job {
    List,
    Create { name: String, directory: String, brief: String },
    Update { id: String, name: String, brief: String },
    Remove { id: String },
    Stop { id: String, thread: String },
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
    Listed(Result<Vec<Project>, Failure>),
    Created(Result<Project, Failure>),
    Wrote(Result<(), Failure>),
    Stopped(Result<(), Failure>),
}

/// No location is named, so the server answers from its own default folder. Projects belong to the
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
                .map(|value| value.as_array().map(|rows| rows.iter().filter_map(Project::parse).collect()).unwrap_or_default()),
        ),
        Job::Create { name, directory, brief } => Reply::Created(
            call(server, "create", json!({ "name": name, "directory": directory, "brief": brief })).await.and_then(|value| {
                Project::parse(&value).ok_or_else(|| Failure::Said(opencode_i18n::t!("rune.projectChat.failed").to_owned()))
            }),
        ),
        Job::Update { id, name, brief } => {
            Reply::Wrote(call(server, "update", json!({ "id": id, "name": name, "brief": brief })).await.map(drop))
        }
        Job::Remove { id } => Reply::Wrote(call(server, "remove", json!({ "id": id })).await.map(drop)),
        Job::Stop { id, thread } => {
            Reply::Stopped(call(server, "stop", json!({ "id": id, "threadID": thread })).await.map(drop))
        }
    }
}
