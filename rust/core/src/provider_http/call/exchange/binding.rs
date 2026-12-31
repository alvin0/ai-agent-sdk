//! Receipt format for a host with a pre-encoded request and observable provider attempts.
//! Only body bytes cross out of band. No credentials or host resources enter the packet.

use super::{Exchange, InvalidReceipt};
use crate::{
    io::bridge::{Effect, Op},
    provider_http::{ProviderCall, SyncEffects, plan},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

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
    #[serde(skip_serializing_if = "Option::is_none")]
    delivery: Option<super::super::Delivery>,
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
    #[serde(skip)]
    Read(u32),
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

    pub(crate) fn logs_response(&self) -> bool {
        self.0.log_response
    }

    /// Retain neither request logging material nor tool or output schemas.
    pub(crate) fn reusable(&self) -> bool {
        !self.0.log_request
            && self.0.headers.iter().all(|(_, value)| value.is_empty())
            && self.0.codec.as_ref().is_some_and(|codec| codec.reusable())
    }

    /// Create an independent decoder and request deadline for this physical attempt.
    pub(crate) fn start(&self, sync: SyncEffects) -> GenerationExchange {
        let rows = Rc::new(Cell::default());
        let mut call = ProviderCall::bound(self.0.clone(), None);
        call.before_read = Some(rows.clone());
        GenerationExchange {
            exchange: call.start(sync),
            rows,
            read: None,
        }
    }
}

/// One isolated reader. A byte receipt names the only outstanding read.
pub(crate) struct GenerationExchange {
    exchange: Exchange,
    rows: super::super::ReadSlot,
    read: Option<u32>,
}

/// A bare read ticket needs no JSON round trip.
pub(crate) enum Dispatch {
    Read(u32),
    Packet(String),
}

impl GenerationExchange {
    /// Settle one action, then publish all work made ready by the same poll.
    pub(crate) fn advance(
        &mut self,
        receipt: Completion,
        encoded: Option<f64>,
        chunk: Option<Vec<u8>>,
    ) -> Result<Dispatch, InvalidReceipt> {
        if self.exchange.done {
            return Err(InvalidReceipt);
        }
        self.apply(receipt, encoded, chunk)?;
        let step = self.exchange.task.poll();
        self.exchange.done = step.done.is_some();
        let rows = self.rows.take();
        if let [
            Op {
                id,
                effect: Effect::Read { .. },
            },
        ] = step.ops.as_slice()
            && step.done.is_none()
            && rows.is_none()
        {
            self.read = Some(*id);
            return Ok(Dispatch::Read(*id));
        }
        let commands = step
            .ops
            .into_iter()
            .map(Command::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        for command in &commands {
            if matches!(command.work, Work::Read) {
                self.read = Some(command.id);
            }
        }
        Self::packet(&Batch {
            commands,
            result: step.done,
            delivery: rows,
        })
    }

    fn packet(batch: &impl Serialize) -> Result<Dispatch, InvalidReceipt> {
        let json = serde_json::to_string(batch).map_err(|_| InvalidReceipt)?;
        Ok(Dispatch::Packet(crate::js_json_utf16::decode_with(json, true)))
    }

    fn apply(
        &mut self,
        receipt: Completion,
        encoded: Option<f64>,
        chunk: Option<Vec<u8>>,
    ) -> Result<(), InvalidReceipt> {
        let task = &self.exchange.task;
        match receipt {
            Completion::Begin => {}
            Completion::Body { id } => {
                let size = encoded
                    .ok_or(InvalidReceipt)?
                    .to_string()
                    .parse::<usize>()
                    .map_err(|_| InvalidReceipt)?;
                task.complete_json(id, json!({"retainedBytes": size}));
            }
            Completion::Head {
                id,
                status,
                headers,
                body,
            } => {
                task.complete_json(id, json!({ "status": status, "headers": headers, "body": body }));
            }
            Completion::Read(ticket) => {
                let id = self.read.filter(|id| *id == ticket).ok_or(InvalidReceipt)?;
                self.read = None;
                task.complete_bytes(id, chunk);
            }
            Completion::Answer { id, value } => task.complete_json(id, value),
            Completion::Failed { id, error } => task.fail(id, error),
            Completion::Abort { reason } => task.abort(reason),
        }
        Ok(())
    }
}
