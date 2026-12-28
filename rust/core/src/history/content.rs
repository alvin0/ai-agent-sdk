//! Validation of the SDK's extensible history content.
mod blocks;
mod borrowed;
pub(crate) use borrowed::View;
mod node;

use crate::io::bridge::policy::{Effect, Fault};
use node::Node;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashSet};

type Validation = Result<(), Fault>;
type Claim<'a> = dyn FnMut(&str, &str) -> Validation + 'a;

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub(crate) fn dispatch(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let path = input.get("path").and_then(Value::as_str).unwrap_or_default();
    let kind = input.get("kind").and_then(Value::as_str).unwrap_or_default();
    if let Some(value) = input.get("value") {
        validate(kind, Node::Inline(Some(value)), path, &mut |kind, id| {
            host(kind, json!(id)).map(|_| ())
        })?;
    } else {
        let host = RefCell::new(host);
        let read = |kind: &str, input| host.try_borrow_mut().map_err(|error| invalid(error.to_string()))?(kind, input);
        let value = Node::live(&read)?;
        validate(kind, value.clone(), path, &mut |kind, id| value.claim(kind, id))?;
    }
    Ok(Value::Null)
}

/// Validate a run of detached messages with one binding call. Each host row
/// carries the ID membership from before the batch.
pub(crate) fn batch(input: &Value) -> Result<Value, Fault> {
    let rows = input
        .as_array()
        .ok_or_else(|| invalid("Expected a history content batch"))?;
    let mut ids = HashSet::new();
    for row in rows {
        let value = row.get("value").unwrap_or(&Value::Null);
        let path = row.get("path").and_then(Value::as_str).unwrap_or_default();
        let seen = row.get("seen") == Some(&Value::Bool(true));
        validate_message(value, path, &mut |kind, id| {
            if seen || !ids.insert((kind.to_owned(), id.to_owned())) {
                return Err(invalid(format!("duplicate {kind} id '{id}'")));
            }
            Ok(())
        })?;
    }
    Ok(Value::Null)
}

/// Validate the only unfixed fields in each detached, single-text user message.
pub(crate) fn text_batch(input: &Value) -> Result<Value, Fault> {
    let rows = input
        .as_array()
        .ok_or_else(|| invalid("Expected a history text batch"))?;
    let mut ids = HashSet::with_capacity(rows.len());
    for row in rows {
        let seq = row.get(0).and_then(Value::as_u64).unwrap_or_default();
        let id = row
            .get(1)
            .and_then(Value::as_str)
            .filter(|id| !id.trim_matches(ecmascript_space).is_empty())
            .ok_or_else(|| {
                invalid(format!(
                    "history entry {seq} user.message.id must be a non-empty string"
                ))
            })?;
        if row.get(3) == Some(&Value::Bool(true)) || !ids.insert(id) {
            return Err(invalid(format!("duplicate message id '{id}'")));
        }
        if !row
            .get(2)
            .and_then(Value::as_str)
            .is_some_and(|role| MESSAGE_ROLES.contains(&role))
        {
            return Err(invalid(format!("history entry {seq} user.message.role is invalid")));
        }
    }
    Ok(Value::Null)
}

const MESSAGE_ROLES: &[&str] = &["system", "user", "assistant"];

fn validate(kind: &str, value: Node<'_>, path: &str, claim: &mut Claim<'_>) -> Validation {
    match kind {
        "message" => message(&value, path, claim),
        "result" => tool_result(&value, path),
        _ => detached(&value, path),
    }
}

/// Validate a portable history message with a journal-supplied ID admission function.
pub fn validate_message(value: &Value, path: &str, claim: &mut Claim<'_>) -> Validation {
    message(&Node::Inline(Some(value)), path, claim)
}

pub(crate) fn validate_stored(value: &crate::model::Message, path: &str, claim: &mut Claim<'_>) -> Validation {
    message(&Node::Message(value), path, claim)
}

fn message(value: &Node<'_>, path: &str, claim: &mut Claim<'_>) -> Validation {
    object(value, path)?;
    let id = value.field("id")?;
    claim("message", nonempty(&id, &format!("{path}.id"))?)?;
    one_of(value, "role", path, MESSAGE_ROLES)?;
    blocks::array(&value.field("content")?, &format!("{path}.content"), claim)?;
    message_source(&value.field("source")?, &format!("{path}.source"))
}

fn message_source(value: &Node<'_>, path: &str) -> Validation {
    object(value, path)?;
    match nonempty(&value.field("kind")?, &format!("{path}.kind"))? {
        "app" => required_text(value, "producer", path),
        "model" => {
            required_text(value, "provider", path)?;
            required_text(value, "model", path)
        }
        "tool" => required_text(value, "callId", path),
        _ => Ok(()),
    }
}

pub(crate) fn valid_attachment(value: &Value) -> bool {
    detached(&Node::Inline(Some(value)), "updatedResult").is_ok()
}

fn detached(value: &Node<'_>, path: &str) -> Validation {
    let mut ids = HashSet::new();
    blocks::array(value, path, &mut |kind, id| {
        if ids.insert((kind.to_owned(), id.to_owned())) {
            Ok(())
        } else {
            Err(invalid(format!("duplicate {kind} id '{id}'")))
        }
    })
}

/// Hold the blocks that an application wrote for a message to the rules of a history entry.
pub(crate) fn check_message_content(blocks: &Value, path: &str) -> Validation {
    detached(&Node::Inline(Some(blocks)), path)
}

/// Hold a result that user code shaped to the rules of a history entry.
pub(crate) fn check_tool_result(value: &Value) -> Validation {
    tool_result(&Node::Inline(Some(value)), "tool-result.result")
}

pub(crate) fn valid_tool_result(value: &View<'_>) -> bool {
    tool_result(&Node::Borrowed(Some(value)), "result").is_ok()
}

pub(crate) fn claim_message(value: &View<'_>, claim: &mut Claim<'_>) -> Validation {
    message(&Node::Borrowed(Some(value)), "message", claim)
}

fn tool_result(value: &Node<'_>, path: &str) -> Validation {
    let is_error = if value.is_object() {
        value.field("isError")?.boolean()
    } else {
        None
    };
    let Some(is_error) = is_error else {
        return Err(invalid(format!("{path}.isError must be a boolean")));
    };
    detached(&value.field("content")?, &format!("{path}.content"))?;
    let context = value.field("additionalContext")?;
    if !context.missing() {
        detached(&context, &format!("{path}.additionalContext"))?;
    }
    let meta = value.field("meta")?;
    if !meta.missing() {
        object(&meta, &format!("{path}.meta"))?;
    }
    outcome(value, path, is_error)
}

fn outcome(value: &Node<'_>, path: &str, is_error: bool) -> Validation {
    if is_error {
        let error = value.field("error")?;
        let error_path = format!("{path}.error");
        object(&error, &error_path)?;
        required_text(&error, "message", &error_path)?;
        required_text(&error, "code", &error_path)?;
        require(value.field("concludesTurn")?.missing(), || {
            format!("{path}.concludesTurn is invalid for a failure")
        })
    } else {
        let concludes = value.field("concludesTurn")?;
        require(concludes.missing() || concludes.boolean() == Some(true), || {
            format!("{path}.concludesTurn must be true when present")
        })
    }
}

fn invalid(message: impl Into<String>) -> Fault {
    Fault::new("TypeError", message)
}

fn object(value: &Node<'_>, path: &str) -> Validation {
    require(value.is_object(), || format!("{path} must be an object"))
}

fn require(condition: bool, message: impl FnOnce() -> String) -> Validation {
    if condition { Ok(()) } else { Err(invalid(message())) }
}

fn nonempty<'a>(value: &'a Node<'_>, path: &str) -> Result<&'a str, Fault> {
    value
        .text()
        .filter(|text| !text.trim_matches(ecmascript_space).is_empty())
        .ok_or_else(|| invalid(format!("{path} must be a non-empty string")))
}

pub(crate) fn ecmascript_space(character: char) -> bool {
    matches!(character, '\u{0009}'..='\u{000d}' | ' ' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn required_text(value: &Node<'_>, name: &str, path: &str) -> Validation {
    nonempty(&value.field(name)?, &format!("{path}.{name}")).map(|_| ())
}

fn one_of(value: &Node<'_>, name: &str, path: &str, choices: &[&str]) -> Validation {
    require(value.field(name)?.string_choice(choices)?, || {
        format!("{path}.{name} is invalid")
    })
}

fn typed(value: &Node<'_>, path: &str, check: impl FnOnce(&Node<'_>) -> bool, expected: &str) -> Validation {
    require(check(value), || format!("{path} must be {expected}"))
}

fn integer(value: &Node<'_>, minimum: f64) -> bool {
    value
        .number()
        .is_some_and(|number| (minimum..=MAX_SAFE_INTEGER).contains(&number) && number.fract() == 0.0)
}
