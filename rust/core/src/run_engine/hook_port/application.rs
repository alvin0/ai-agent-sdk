//! Decisions shared by application questions and the children of tools.
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reply {
    Open,
    Throw,
    Abort,
    Value,
    Reject,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Answer {
    Dispatch,
    Answered,
    Aborted,
    Failed,
    Unanswered,
}

fn answer(reply: Reply, stopped: bool, parent: bool, cancelled: bool) -> Answer {
    use crate::mode::user_input::{InputSettlement, input_settlement};
    if matches!(reply, Reply::Throw) {
        return Answer::Failed;
    }
    match input_settlement(stopped, !parent) {
        InputSettlement::Aborted => return Answer::Aborted,
        InputSettlement::Timeout => return Answer::Unanswered,
        InputSettlement::Answered => {}
    }
    match reply {
        Reply::Open => Answer::Dispatch,
        Reply::Value if cancelled => Answer::Aborted,
        Reply::Value => Answer::Answered,
        _ => Answer::Failed,
    }
}

pub(super) fn question(reply: Reply, stopped: bool, parent: bool, cancelled: bool) -> serde_json::Value {
    serde_json::json!(answer(reply, stopped, parent, cancelled))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Stage {
    Prepare,
    Authorize,
    Checkpoint,
    Review,
    ExecutePlain,
    Execute,
    Ask,
    Answer,
}

pub(super) fn interrupt(stage: Stage) -> serde_json::Value {
    let (name, close, review) = match stage {
        Stage::Prepare | Stage::Authorize => ("authorization", true, false),
        Stage::Checkpoint => ("checkpoint", false, false),
        Stage::Review => ("finalization", false, true),
        _ => ("execution", false, false),
    };
    serde_json::json!({"stage":name,"close":close,"review":review})
}

/// A non-string key, even if it would be invisible on the wire, rejects the reply.
pub(super) fn envelope(load: bool, keys: Vec<Option<String>>) -> serde_json::Value {
    for key in keys {
        match key.as_deref() {
            Some("revision") => {}
            Some("snapshot") if load => {}
            _ => return serde_json::Value::Null,
        }
    }
    serde_json::json!(crate::run_engine::memory::SNAPSHOT_VERSION)
}
