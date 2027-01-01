//! A2A message and task projections, agent cards, and bounded streams.

pub mod binding;
pub mod capacity;
mod cards;
pub(crate) mod contexts;
mod deep;
pub mod definition;
pub mod dispose;
pub mod executor;
pub mod fault;
pub mod handler;
pub mod injected;
pub mod links;
pub mod list;
mod messages;
pub mod opening;
pub mod peer;
mod policy;
pub mod publication;
mod rpc;
pub mod server;
pub mod updates;
pub use links::Breach;
pub mod tasks;
#[cfg(feature = "js-glue")]
pub(crate) mod unary;
mod wire;
pub use rpc::Sse;
mod stream;

pub use stream::Stream;

use crate::js_json_utf16;
use serde_json::{Value, json};

pub fn call_json(operation: &str, args: &str) -> Result<String, String> {
    let encoded;
    let args = if operation == "rpcDecode" {
        args
    } else {
        encoded = js_json_utf16::encode(args);
        &encoded
    };
    let args: Vec<Value> = match serde_json::from_str(args) {
        Ok(array) => array,
        Err(error) if error.to_string().starts_with("recursion limit exceeded") => {
            return deep::project(operation, args).ok_or_else(|| error.to_string());
        }
        Err(error) => return Err(error.to_string()),
    };
    let result = call(operation, &args)?;
    if operation == "rpcDecode"
        && result.get("syntax").is_some()
        && let Some(response) = deep::rpc_reply(&args)
    {
        return Ok(response);
    }
    Ok(js_json_utf16::decode_with(result.to_string(), true))
}

pub fn call(operation: &str, args: &[Value]) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    match operation {
        "normalizeResult" => Ok(messages::normalize(arg(0))),
        "contentPart" => Ok(messages::content_part(arg(0))),
        "partsToContent" => Ok(messages::parts_to_content(arg(0))),
        "agentMessage" => Ok(messages::agent_message(arg(0), arg(1), arg(2))),
        "task" => Ok(messages::task(arg(0), arg(1))),
        "status" => Ok(messages::server_status(
            arg(0).as_str().unwrap_or_default(),
            arg(1),
            arg(2),
        )),
        "artifact" => Ok(messages::artifact(
            arg(0),
            arg(1).as_str().unwrap_or_default(),
            arg(2),
            arg(3),
        )),
        "taskAdmission" => Ok(policy::task_admission(arg(0))),
        "rpcRequest" => Ok(rpc::request(arg(0).as_str().unwrap_or_default(), arg(1), arg(2))),
        "rpcDecode" => Ok(rpc::decode(
            arg(0).as_str().unwrap_or_default(),
            arg(1),
            arg(2).as_str().unwrap_or_default(),
            arg(3) == true,
        )),
        "redirect" => Ok(policy::redirect(arg(0))),
        "redirectMethod" => Ok(policy::redirect_method(arg(0))),
        "key" => policy::key(arg(0), arg(1).as_str().unwrap_or_default(), arg(2) == true),
        "expired" => Ok(json!(policy::expired(arg(0), arg(1), arg(2)))),
        "atCapacity" => Ok(json!(policy::at_capacity(arg(0), arg(1)))),
        "request" => Ok(messages::send_request(arg(0), arg(1), arg(2))),
        "agentCard" => cards::card(arg(0), arg(1)),
        "security" => cards::security(arg(0), arg(1)).map(|()| Value::Null),
        "endpoint" => cards::endpoint(arg(0), arg(1), arg(2).as_str().unwrap_or("endpoint")).map(|()| Value::Null),
        "privateHostname" => Ok(json!(cards::private_hostname(arg(0).as_str().unwrap_or_default()))),
        "positiveInteger" => Ok(json!(crate::code_mode::integer(arg(0), 1.0).is_some())),
        _ => Err(format!("Unknown A2A operation '{operation}'")),
    }
}

const TASK: u32 = 1;
const MESSAGE: u32 = 2;
const STATUS_UPDATE: u32 = 3;
const ARTIFACT_UPDATE: u32 = 4;

const UNDEFINED: u32 = 0;
const NULL: u32 = 1;
const COMPLETED: u32 = 2;

const ID_UNKNOWN: u32 = 0;
const ID_EMPTY: u32 = 1;

const MISSING: u32 = 0;
const MESSAGE_ONLY: u32 = 1;
const MESSAGE_TASK: u32 = 2;
const TASK_ONLY: u32 = 3;
const UPDATES_ONLY: u32 = 4;
const NEEDS_ID: u32 = 5;

const SUCCEEDED: u32 = 8;
const ARTIFACT_TEXT: u32 = 16;
const STATUS_TEXT: u32 = 32;

#[derive(Debug)]
pub struct A2AStream {
    max_events: f64,
    max_bytes: f64,
    events: f64,
    bytes: f64,
    status: u32,
    task_status: Option<u32>,
    message: bool,
    artifact_text: bool,
    status_text: bool,
}

impl A2AStream {
    #[must_use]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            max_events,
            max_bytes,
            events: 0.0,
            bytes: 0.0,
            status: UNDEFINED,
            task_status: None,
            message: false,
            artifact_text: false,
            status_text: false,
        }
    }

    pub fn event(&mut self, bytes: f64) -> u32 {
        self.admit(bytes).map_or(0, Breach::code)
    }
    fn admit(&mut self, bytes: f64) -> Option<Breach> {
        self.events += 1.0;
        self.bytes += bytes;
        if self.events > self.max_events {
            Some(Breach::Events)
        } else if self.bytes > self.max_bytes {
            Some(Breach::Bytes)
        } else {
            None
        }
    }

    pub fn observe(&mut self, kind: u32, status: u32, has_text: bool) {
        match kind {
            TASK => {
                self.task_status = Some(status);
                self.status = status;
            }
            MESSAGE => self.message = true,
            STATUS_UPDATE => {
                self.status = status;
                self.status_text |= has_text;
            }
            ARTIFACT_UPDATE => self.artifact_text |= has_text,
            _ => {}
        }
    }

    #[must_use]
    pub fn result(&self, task_id: u32) -> u32 {
        let kind = self.kind(task_id);
        let status = if kind == TASK_ONLY && (self.status == UNDEFINED || self.status == NULL) {
            self.task_status.unwrap_or(UNDEFINED)
        } else {
            self.status
        };
        let success = if status == COMPLETED { SUCCEEDED } else { 0 };
        let text = if self.artifact_text {
            ARTIFACT_TEXT
        } else if self.status_text {
            STATUS_TEXT
        } else {
            0
        };
        kind | success | text
    }

    fn kind(&self, task_id: u32) -> u32 {
        if self.message && self.status == UNDEFINED {
            return MESSAGE_ONLY;
        }
        if !self.message && self.task_status.is_some() {
            return TASK_ONLY;
        }
        if task_id == ID_UNKNOWN {
            return NEEDS_ID;
        }
        match (self.message, task_id == ID_EMPTY) {
            (true, true) => MESSAGE_ONLY,
            (true, false) => MESSAGE_TASK,
            (false, true) => MISSING,
            (false, false) => UPDATES_ONLY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_exact_limits_and_prioritizes_event_overflow() {
        let mut stream = A2AStream::new(2.0, 10.0);
        assert_eq!(stream.event(10.0), 0);
        assert_eq!(stream.event(1.0), 2);
        assert_eq!(stream.event(1.0), 1);
    }

    #[test]
    fn selects_message_task_and_streamed_text_in_order() {
        let mut stream = A2AStream::new(10.0, 100.0);
        assert_eq!(stream.result(ID_UNKNOWN), NEEDS_ID);
        assert_eq!(stream.result(ID_EMPTY), MISSING);
        stream.observe(MESSAGE, UNDEFINED, false);
        assert_eq!(stream.result(ID_UNKNOWN), MESSAGE_ONLY);
        stream.observe(STATUS_UPDATE, COMPLETED, true);
        assert_eq!(stream.result(2), MESSAGE_TASK | SUCCEEDED | STATUS_TEXT);
        stream.observe(ARTIFACT_UPDATE, UNDEFINED, true);
        stream.observe(STATUS_UPDATE, 3, true);
        assert_eq!(stream.result(2), MESSAGE_TASK | ARTIFACT_TEXT);
    }

    #[test]
    fn falls_back_to_original_task_state_only_when_current_status_is_nullish() {
        let mut stream = A2AStream::new(10.0, 100.0);
        stream.observe(TASK, COMPLETED, false);
        stream.observe(STATUS_UPDATE, NULL, false);
        assert_eq!(stream.result(ID_UNKNOWN), TASK_ONLY | SUCCEEDED);
        stream.observe(STATUS_UPDATE, 3, true);
        assert_eq!(stream.result(ID_UNKNOWN), TASK_ONLY | STATUS_TEXT);
    }
}
