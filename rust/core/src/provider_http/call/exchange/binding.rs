//! Receipt format for a host with a pre-encoded request and observable provider attempts.
//! Only body bytes cross out of band. No credentials or host resources enter the packet.

use super::{Exchange, InvalidReceipt};
use crate::{
    io::bridge::{Effect, Op},
    provider_http::{ProviderCall, SyncEffects, plan},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Work {
    Body,
    Endpoint,
    Start { info: Value },
    End { outcome: Value },
    RequestLog { record: Value },
    ResponseLog { record: Value },
    Classify { failure: Value },
    Date { text: Value },
    Send { method: String, url: String },
    Read,
    Wait { ms: u64 },
    Deliver { rows: Vec<Value> },
    Cancel { reason: Value },
    Release,
}

#[derive(Serialize)]
struct Command {
    id: u32,
    #[serde(flatten)]
    work: Work,
}

impl TryFrom<Op> for Command {
    type Error = InvalidReceipt;

    fn try_from(op: Op) -> Result<Self, Self::Error> {
        let work = match op.effect {
            Effect::Fetch { method, url, .. } => Work::Send { method, url },
            Effect::Read { .. } | Effect::ReadRun { .. } => Work::Read,
            Effect::DropBody => Work::Release,
            Effect::Sleep { ms } => Work::Wait { ms },
            Effect::Call { callback, value } => callback_work(&callback, value)?,
            Effect::Emit(value) => Work::Deliver { rows: vec![value] },
            Effect::EmitBatch(rows) => Work::Deliver { rows },
            Effect::Abort(reason) => Work::Cancel { reason },
            Effect::CallBytes { .. } => return Err(InvalidReceipt),
        };
        Ok(Self { id: op.id, work })
    }
}

fn callback_work(name: &str, value: Value) -> Result<Work, InvalidReceipt> {
    Ok(match name {
        "body" => Work::Body,
        "endpoint" => Work::Endpoint,
        "startAttempt" => Work::Start { info: value },
        "endAttempt" => Work::End { outcome: value },
        "requestLog" => Work::RequestLog { record: value },
        "responseLog" => Work::ResponseLog { record: value },
        "errorCode" => Work::Classify { failure: value },
        "parseDate" => Work::Date { text: value },
        _ => return Err(InvalidReceipt),
    })
}

#[derive(Serialize)]
struct Batch {
    commands: Vec<Command>,
    result: Option<Result<Value, Value>>,
}

/// A receipt is scoped to the closure for this attempt. Byte arrays are never JSON encoded.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Completion {
    Begin,
    Body {
        id: u32,
    },
    Head {
        id: u32,
        status: u16,
        headers: Vec<(String, String)>,
        body: bool,
    },
    Read {
        id: u32,
    },
    Eof {
        id: u32,
    },
    Answer {
        id: u32,
        #[serde(default)]
        value: Value,
    },
    Failed {
        id: u32,
        error: Value,
    },
    Abort {
        reason: Value,
    },
}

/// A validated plan can be used concurrently. Mutable stream state belongs to the attempt.
pub(crate) struct GenerationPlan(std::rc::Rc<crate::provider_http::Request>);

impl GenerationPlan {
    /// Validate the complete current snapshot, including limits and codec settings.
    pub(crate) fn capture(text: &str) -> serde_json::Result<Self> {
        Ok(Self(plan::generation(text)?.into()))
    }

    /// Retain neither request logging material nor tool or output schemas.
    pub(crate) fn reusable(&self) -> bool {
        !self.0.log_request
            && self.0.headers.iter().all(|(_, value)| value.is_empty())
            && self.0.codec.as_ref().is_some_and(|codec| codec.reusable())
    }

    /// Create an independent decoder and request deadline for this physical attempt.
    pub(crate) fn start(&self, sync: SyncEffects) -> Exchange {
        ProviderCall::bound(self.0.clone(), None).start(sync)
    }
}

impl Exchange {
    /// Settle one action, then publish all work made ready by the same poll.
    pub(crate) fn advance(
        &mut self,
        receipt: Completion,
        encoded: Option<f64>,
        chunk: Option<Vec<u8>>,
    ) -> Result<String, InvalidReceipt> {
        if self.done {
            return Err(InvalidReceipt);
        }
        self.apply(receipt, encoded, chunk)?;
        let step = self.task.poll();
        let commands = step.ops.into_iter().map(Command::try_from).collect::<Result<_, _>>()?;
        self.done = step.done.is_some();
        let batch = Batch {
            commands,
            result: step.done,
        };
        let json = serde_json::to_string(&batch).map_err(|_| InvalidReceipt)?;
        Ok(crate::js_json_utf16::decode_with(json, true))
    }

    fn apply(&self, receipt: Completion, encoded: Option<f64>, chunk: Option<Vec<u8>>) -> Result<(), InvalidReceipt> {
        match receipt {
            Completion::Begin => {}
            Completion::Body { id } => {
                let size = encoded
                    .ok_or(InvalidReceipt)?
                    .to_string()
                    .parse::<usize>()
                    .map_err(|_| InvalidReceipt)?;
                self.task.complete_json(id, json!({"retainedBytes": size}));
            }
            Completion::Head {
                id,
                status,
                headers,
                body,
            } => {
                self.task
                    .complete_json(id, json!({ "status": status, "headers": headers, "body": body }));
            }
            Completion::Read { id } => self.task.complete_bytes(id, Some(chunk.ok_or(InvalidReceipt)?)),
            Completion::Eof { id } => self.task.complete_bytes(id, None),
            Completion::Answer { id, value } => self.task.complete_json(id, value),
            Completion::Failed { id, error } => self.task.fail(id, error),
            Completion::Abort { reason } => self.task.abort(reason),
        }
        Ok(())
    }
}
