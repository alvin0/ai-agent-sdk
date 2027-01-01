//! A program's serial child port and its first terminal refusal.

use super::program_constants as codes;
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub struct Program {
    maximum: f64,
    requests: u32,
    sequence: u32,
    pending: bool,
    closed: Option<Value>,
    conclusion: Option<Value>,
}

impl Program {
    pub fn new(maximum: f64) -> Self {
        Self {
            maximum,
            requests: 0,
            sequence: 0,
            pending: false,
            closed: None,
            conclusion: None,
        }
    }

    pub fn step(&mut self, event: &str, input: &Value) -> Value {
        let name = input.as_str().unwrap_or_default();
        match event {
            "request" => self.request(),
            "sequence" => {
                self.sequence = self.sequence.saturating_add(1);
                json!(self.sequence)
            }
            "settled" => {
                self.pending = false;
                Value::Null
            }
            "close" => self.latch(refusal(codes::CLOSED, "the program has ended")),
            "abort" => self.latch(refusal(codes::CLOSED, "the program was cancelled")),
            "fatal" => self.latch(refusal(codes::CLOSED, "an earlier tool call failed fatally")),
            "authority" => self.latch(refusal(codes::CLOSED, "retained-result authority could not be checked")),
            "budget" => self.latch(refusal(
                codes::BUDGET_EXHAUSTED,
                "the turn has spent its tool-call budget",
            )),
            "stale" => self.latch(refusal(
                codes::STALE_CATALOG,
                &format!("\"{name}\" changed after the program started"),
            )),
            "changed" => self.latch(refusal(
                codes::STALE_CATALOG,
                &format!("\"{name}\" changed while the program was running"),
            )),
            "refusal" => self.refusal(),
            "available" => json!(self.closed.is_none()),
            "conclude" => self.conclusion.get_or_insert_with(|| input.clone()).clone(),
            "conclusion" => self.conclusion.clone().unwrap_or_default(),
            _ => Value::Null,
        }
    }

    fn request(&mut self) -> Value {
        if let Some(reason) = &self.closed {
            return reason.clone();
        }
        if self.pending {
            return refusal(codes::CALL_IN_FLIGHT, "a program may run one tool call at a time");
        }
        self.requests = self.requests.saturating_add(1);
        if f64::from(self.requests) > self.maximum {
            let reason = refusal(
                codes::CALL_CAP,
                &format!("the program reached its limit of {} tool calls", self.maximum,),
            );
            return self.latch(reason);
        }
        self.pending = true;
        Value::Null
    }

    fn latch(&mut self, reason: Value) -> Value {
        self.closed.get_or_insert(reason).clone()
    }

    fn refusal(&self) -> Value {
        self.closed
            .clone()
            .unwrap_or_else(|| refusal(codes::CLOSED, "the program is closed"))
    }

    pub fn binding(&mut self, operation: &str, input: &str) -> serde_json::Result<String> {
        let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
        let output = self.step(operation, &input);
        Ok(crate::js_json_utf16::decode_with(
            serde_json::to_string(&output)?,
            false,
        ))
    }
}

pub(super) fn refusal(code: &str, message: &str) -> Value {
    json!({ "ok": false, "code": code, "message": message })
}

/// Maximum serialized size of a child call in a program.
pub(crate) const ARGUMENT_BYTES: u32 = 64 * 1024;

pub fn capture(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let name = input.as_str().unwrap_or_default();
    if host("granted", Value::Null)? != true {
        return Ok(refusal(
            codes::NOT_ALLOWED,
            &format!("the program may not call \"{name}\""),
        ));
    }
    if host("current", Value::Null)? != true {
        return Ok(json!({ "stale": true }));
    }
    if host("defined", Value::Null)? != true {
        return Ok(refusal(
            "UNKNOWN_TOOL",
            &format!("no tool named \"{name}\" is available"),
        ));
    }
    let arguments = host("arguments", Value::Null)?;
    if arguments
        .as_str()
        .is_some_and(|value| u32::try_from(value.len()).is_ok_and(|n| n <= ARGUMENT_BYTES))
    {
        Ok(json!({ "arguments": arguments }))
    } else {
        Ok(refusal(
            codes::INVALID_ARGUMENTS,
            "tool arguments must be JSON within the size limit",
        ))
    }
}

pub fn loaded(input: &Value) -> Value {
    let reason = match input.as_str() {
        Some("unknown") => "not available to this program",
        Some(reason) => reason,
        None => return refusal(codes::RESULT_UNAVAILABLE, "no retained result is available"),
    };
    refusal(codes::RESULT_UNAVAILABLE, &format!("the retained result is {reason}"))
}

pub fn schema(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input == false {
        return Ok(json!("unknown"));
    }
    Ok(json!(if host("supported", Value::Null)? == true {
        "declared"
    } else {
        "unsupported"
    }))
}
