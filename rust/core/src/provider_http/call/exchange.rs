#[cfg(feature = "js-glue")]
pub(super) mod binding;
use super::{BridgeTask, Credential, Value};
use crate::{
    io::{
        HttpRequest, HttpResponse,
        bridge::{Effect, Op},
    },
    model::StreamChunk,
};
use serde_json::json;
use std::collections::BTreeMap;

/// An outstanding effect. IDs are scoped to one exchange.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Ticket(u32);

/// Host work. A timer and a body read can be pending at the same time.
#[derive(Debug)]
pub enum Action {
    /// Deliver the redacted response record and acknowledge it with Receipt::Ready.
    ResponseLog(Ticket, Box<super::ProviderResponseLogRecord>),
    /// Resolve a credential and keep it in the host until the exchange ends.
    Credential(Ticket, Credential),
    /// Insert any resolved credential, then perform this exact request.
    Send(Ticket, HttpRequest),
    /// Read bytes from the supplied response body.
    Read(Ticket, Ticket),
    /// Wait the specified number of milliseconds.
    Wait(Ticket, u64),
    /// Parse the date supplied in a Retry-After header.
    ParseDate(Ticket, String),
    /// Deliver a batch in order before acknowledging more demand.
    Chunks(Ticket, Vec<StreamChunk>),
    /// Discard an outstanding operation. No acknowledgement is needed.
    Cancel(Ticket),
    /// Release the indicated response body. No acknowledgement is needed.
    Close(Ticket),
}

/// Completion of one pending action. A failed operation carries no credential or response content.
#[derive(Debug)]
pub enum Receipt {
    /// The host has resolved the credential or finished processing a log record.
    Ready,
    /// Response metadata. The body flag indicates an available stream.
    Head(HttpResponse<bool>),
    /// A network chunk, or end of input.
    Bytes(Option<Vec<u8>>),
    /// A timer expired.
    Elapsed,
    /// A parsed HTTP date in epoch milliseconds, if valid.
    Date(Option<i64>),
    /// The consumer is ready for the next batch.
    Consumed,
    /// The deadline for receiving response headers expired.
    HeadTimeout,
    /// The host failed to complete the requested operation.
    Failed,
}

/// Portable terminal error, excluding raw response text and error causes.
#[derive(Debug)]
pub struct CallFailure {
    /// Stable model error code.
    pub code: String,
    /// Provider diagnostic. Hosts must redact any echoed credentials before publication.
    pub message: String,
    /// Server delay after parsing either seconds or an HTTP date.
    pub retry_after: Option<std::time::Duration>,
    /// Retry classification, independent of a particular application's remaining budget.
    pub retryable: bool,
    /// HTTP status if the server returned one.
    pub status: Option<u16>,
}

impl From<Value> for CallFailure {
    fn from(error: Value) -> Self {
        let text = |key: &str| error.get(key).and_then(Value::as_str);
        let code = text("code").unwrap_or("TRANSPORT");
        let retryable = error.get("retryable").and_then(Value::as_bool);
        let delay = error.get("providerRetryAfterMs").and_then(Value::as_f64);
        Self {
            code: code.into(),
            message: text("message").unwrap_or("Provider request failed").into(),
            retry_after: delay.and_then(|ms| std::time::Duration::try_from_secs_f64(ms / 1000.0).ok()),
            retryable: retryable.unwrap_or_else(|| crate::runtime::config::DEFAULT_CODES.contains(&code)),
            status: error
                .get("status")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok()),
        }
    }
}

/// The actions from one turn of the exchange. Process cleanup even with a terminal result.
#[derive(Debug)]
pub struct Packet {
    /// Side effects in issue order.
    pub actions: Vec<Action>,
    /// Completion after final cleanup, or another receipt is needed.
    pub result: Option<Result<(), CallFailure>>,
}

/// An unknown, repeated or mismatched host completion.
#[derive(Debug, PartialEq, Eq)]
pub struct InvalidReceipt;

impl std::fmt::Display for InvalidReceipt {
    fn fmt(&self, writer: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writer.write_str("invalid provider effect completion")
    }
}

impl std::error::Error for InvalidReceipt {}

#[derive(PartialEq)]
enum Pending {
    Acknowledge,
    Send,
    Read,
    Wait,
    Parse,
    Chunks,
}

impl Action {
    fn pending(&self) -> Option<Pending> {
        match self {
            Self::Credential(..) | Self::ResponseLog(..) => Some(Pending::Acknowledge),
            Self::Send(..) => Some(Pending::Send),
            Self::Read(..) => Some(Pending::Read),
            Self::Wait(..) => Some(Pending::Wait),
            Self::ParseDate(..) => Some(Pending::Parse),
            Self::Chunks(..) => Some(Pending::Chunks),
            Self::Cancel(_) | Self::Close(_) => None,
        }
    }
}

/// One local provider exchange with isolated cancellation and demand.
pub struct Exchange {
    task: BridgeTask,
    credential: Option<Credential>,
    pending: BTreeMap<Ticket, Pending>,
    done: bool,
}

impl Exchange {
    /// Initialize the driver before the first credential or HTTP operation.
    pub(super) fn new(task: BridgeTask, credential: Option<Credential>) -> Self {
        Self {
            task,
            credential,
            pending: BTreeMap::new(),
            done: false,
        }
    }

    /// Poll once after opening or submitting one or more completions.
    pub fn poll(&mut self) -> Result<Packet, InvalidReceipt> {
        if self.done {
            return Err(InvalidReceipt);
        }
        let step = self.task.poll();
        let actions = step
            .ops
            .into_iter()
            .map(|op| self.issue(op))
            .collect::<Result<Vec<_>, _>>()?;
        self.done = step.done.is_some();
        let result = step.done.map(|outcome| outcome.map(|_| ()).map_err(CallFailure::from));
        Ok(Packet { actions, result })
    }

    /// Submit exactly one completion. A rejected receipt leaves the operation pending.
    pub fn complete(&mut self, ticket: Ticket, receipt: Receipt) -> Result<(), InvalidReceipt> {
        if self.done {
            return Err(InvalidReceipt);
        }
        let pending = self.pending.get(&ticket).ok_or(InvalidReceipt)?;
        match (pending, receipt) {
            (Pending::Send, Receipt::HeadTimeout) => {
                self.task.fail(ticket.0, json!({"providerFailure":{"code":"TIMEOUT"}}));
            }
            (_, Receipt::Failed) => self.task.fail(ticket.0, Value::Null),
            (Pending::Send, Receipt::Head(head)) => {
                self.task.complete_json(
                    ticket.0,
                    json!({"status":head.status,"headers":head.headers,"body":head.body}),
                );
            }
            (Pending::Read, Receipt::Bytes(bytes)) => self.task.complete_bytes(ticket.0, bytes),
            (Pending::Wait, Receipt::Elapsed)
            | (Pending::Acknowledge, Receipt::Ready)
            | (Pending::Chunks, Receipt::Consumed) => self.task.complete_json(ticket.0, Value::Null),
            (Pending::Parse, Receipt::Date(at)) => self.task.complete_json(ticket.0, json!(at)),
            _ => return Err(InvalidReceipt),
        }
        self.pending.remove(&ticket);
        Ok(())
    }

    /// Cancel outstanding work. Poll again for pending cleanup and the terminal result.
    pub fn abort(&mut self) {
        self.task.abort(json!({"code":"ABORTED"}));
    }

    /// Abort an unfinished stream and collect the immediately available cleanup
    /// record, if logging was enabled. A submitted log is never delivered twice.
    /// Use only when abandoning the exchange. No further work should be issued.
    pub fn interrupted_log(&mut self) -> Option<super::ProviderResponseLogRecord> {
        if self.done {
            return None;
        }
        self.abort();
        self.poll().ok()?.actions.into_iter().find_map(|action| match action {
            Action::ResponseLog(_, record) => Some(*record),
            _ => None,
        })
    }

    fn issue(&mut self, op: Op) -> Result<Action, InvalidReceipt> {
        let ticket = Ticket(op.id);
        let action = match op.effect {
            Effect::Fetch {
                method,
                url,
                headers,
                has_body,
            } => {
                let body = has_body.then(|| self.task.request_body(op.id)).flatten();
                Action::Send(
                    ticket,
                    HttpRequest {
                        method,
                        url,
                        headers,
                        body,
                    },
                )
            }
            Effect::Read { body } | Effect::ReadRun { body, .. } => Action::Read(ticket, Ticket(body)),
            Effect::DropBody => Action::Close(ticket),
            Effect::Sleep { ms } => Action::Wait(ticket, ms),
            Effect::Call { callback, value } if callback == "responseLog" => {
                Action::ResponseLog(ticket, serde_json::from_value(value).map_err(|_| InvalidReceipt)?)
            }
            Effect::Call { callback, .. } if callback == "credential" => {
                Action::Credential(ticket, self.credential.take().ok_or(InvalidReceipt)?)
            }
            Effect::Call { callback, value } if callback == "parseDate" => {
                Action::ParseDate(ticket, value.as_str().ok_or(InvalidReceipt)?.into())
            }
            Effect::Emit(value) => chunks(ticket, vec![value])?,
            Effect::EmitBatch(values) => chunks(ticket, values)?,
            Effect::Abort(_) => {
                self.pending.remove(&ticket);
                Action::Cancel(ticket)
            }
            _ => return Err(InvalidReceipt),
        };
        if let Some(pending) = action.pending() {
            self.pending.insert(ticket, pending);
        }
        Ok(action)
    }
}

fn chunks(ticket: Ticket, values: Vec<Value>) -> Result<Action, InvalidReceipt> {
    let chunks = values.into_iter().map(typed_chunk).collect::<Result<Vec<_>, _>>();
    Ok(Action::Chunks(ticket, chunks.map_err(|_| InvalidReceipt)?))
}

// A JS-compatible codec can emit 0.0 for the first block. Serde would otherwise
// decode the entire row as an unknown extension instead of a typed text or tool chunk.
fn typed_chunk(mut row: Value) -> serde_json::Result<StreamChunk> {
    if let Some(index) = row.get_mut("index")
        && index.is_f64()
        && let Some(number) = index.as_f64()
        && let Ok(integer) = ryu_js::Buffer::new().format(number).parse::<u32>()
    {
        *index = Value::from(integer);
    }
    serde_json::from_value(row)
}
