use crate::{
    io::bridge::policy::{Effect, Fault},
    js_text::is_js_whitespace,
};
use serde_json::{Value, json};
use std::collections::HashSet;

type InputResult<T> = Result<T, Fault>;

pub fn parse(host: &mut Effect<'_>) -> InputResult<Value> {
    let root = host("root", Value::Null)?;
    object(&root, "request_user_input arguments")?;
    let questions = field(host, &root, "questions")?;
    let length = count(&questions, 1, "questions must contain one to three items")?;
    let mut ids = HashSet::new();
    let mut parsed = Vec::new();
    for index in 0..length {
        let question = item(host, &questions, index)?;
        if kind(&question) == Some("hole") {
            parsed.push(Value::Null);
        } else {
            parsed.push(parse_question(host, &question, index, &mut ids)?);
        }
    }
    Ok(json!({ "questions": parsed }))
}

fn parse_question(
    host: &mut Effect<'_>,
    question: &Value,
    index: u64,
    ids: &mut HashSet<String>,
) -> InputResult<Value> {
    let path = format!("questions[{index}]");
    object(question, &path)?;
    let id = string(host, question, "id", &path)?;
    if !snake_case(&id) {
        return Err(error(format!("{path}.id must be snake_case")));
    }
    if !ids.insert(id.clone()) {
        return Err(error(format!("question id \"{id}\" is duplicated")));
    }
    let header = string(host, question, "header", &path)?;
    let text = string(host, question, "question", &path)?;
    let options = field(host, question, "options")?;
    let length = count(
        &options,
        2,
        &format!("{path}.options must contain two or three choices"),
    )?;
    let mut choices = Vec::new();
    for index in 0..length {
        let option = item(host, &options, index)?;
        if kind(&option) == Some("hole") {
            choices.push(Value::Null);
            continue;
        }
        let path = format!("{path}.options[{index}]");
        object(&option, &path)?;
        let label = string(host, &option, "label", &path)?;
        let description = string(host, &option, "description", &path)?;
        choices.push(json!({"label": label, "description": description}));
    }
    Ok(json!({"id": id, "header": header, "question": text, "options": choices, "allowFreeForm": true}))
}

fn error(message: impl Into<String>) -> Fault {
    Fault::new("Error", message)
}

fn kind(node: &Value) -> Option<&str> {
    node.get(0).and_then(Value::as_str)
}

fn object(node: &Value, path: &str) -> InputResult<()> {
    if kind(node) == Some("object") {
        Ok(())
    } else {
        Err(error(format!("{path} must be an object")))
    }
}

fn count(node: &Value, minimum: u64, message: &str) -> InputResult<u64> {
    node.get(2)
        .and_then(Value::as_u64)
        .filter(|length| kind(node) == Some("array") && (minimum..=3).contains(length))
        .ok_or_else(|| error(message))
}

fn field(host: &mut Effect<'_>, node: &Value, key: &str) -> InputResult<Value> {
    host("field", json!([node.get(1), key]))
}

fn item(host: &mut Effect<'_>, node: &Value, index: u64) -> InputResult<Value> {
    host("item", json!([node.get(1), index]))
}

fn string(host: &mut Effect<'_>, node: &Value, key: &str, path: &str) -> InputResult<String> {
    let value = field(host, node, key)?;
    value
        .get(2)
        .and_then(Value::as_str)
        .filter(|text| kind(&value) == Some("string") && text.encode_utf16().any(|unit| !is_js_whitespace(unit)))
        .map(str::to_owned)
        .ok_or_else(|| error(format!("{path}.{key} must be a non-empty string")))
}

fn snake_case(id: &str) -> bool {
    let mut bytes = id.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub const MISSING_ANSWERS: &str = "the response has no answers";

#[derive(Clone, Copy)]
pub enum ResponseProblem {
    Invalid,
    Unknown,
}

impl ResponseProblem {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Invalid => "no valid answer for \"",
            Self::Unknown => "an answer for unknown question \"",
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Form {
    Answers,
    Answer,
    Key,
}

impl Form {
    pub(crate) fn problem(self, present: bool, texts: Option<bool>) -> Option<&'static str> {
        match self {
            Self::Answers if !present => Some(MISSING_ANSWERS),
            Self::Answer if !present || texts != Some(true) => Some(ResponseProblem::Invalid.prefix()),
            Self::Key if !present => Some(ResponseProblem::Unknown.prefix()),
            _ => None,
        }
    }
}

/// Check a portable answer against the question identities in publication order.
pub fn response_problem(questions: &[&str], response: &serde_json::Value) -> Option<String> {
    let Some(answers) = response.get("answers").and_then(serde_json::Value::as_object) else {
        return Some(MISSING_ANSWERS.to_owned());
    };
    for id in questions {
        let values = answers
            .get(*id)
            .and_then(|answer| answer.get("answers"))
            .and_then(Value::as_array);
        let present = values.is_some_and(|items| !items.is_empty());
        let texts = values.map(|items| {
            items.iter().all(|v| {
                v.as_str()
                    .is_some_and(|s| !crate::provider_http::policy::js_trim(s).is_empty())
            })
        });
        if let Some(prefix) = Form::Answer.problem(present, texts) {
            return Some(format!("{prefix}{id}\""));
        }
    }
    answers
        .keys()
        .find(|id| !questions.contains(&id.as_str()))
        .map(|id| format!("{}{id}\"", ResponseProblem::Unknown.prefix()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputSettlement {
    Timeout,
    Aborted,
    Answered,
}

pub fn input_settlement(abort: bool, timed_out: bool) -> InputSettlement {
    if !abort {
        InputSettlement::Answered
    } else if timed_out {
        InputSettlement::Timeout
    } else {
        InputSettlement::Aborted
    }
}

pub fn timeout_message(wait_ms: f64) -> String {
    let seconds = (wait_ms / 1000.0).round();
    format!(
        "The user did not answer within {seconds} seconds. Continue without their answer: \
         state the assumption you make for each open question, and do not ask the same questions again in this run."
    )
}

/// Description for human-in-loop mode or ordinary deep mode.
pub fn description(interactive: bool) -> &'static str {
    if interactive {
        concat!(
            "Ask the user one to three short questions when a material choice or missing fact requires human input, ",
            "then wait for the response. Provide 2-3 mutually exclusive suggestions; ",
            "free-form input is added by the client."
        )
    } else {
        concat!(
            "Ask the user one to three short clarification questions only when blocked, then wait for the response. ",
            "Provide suggested choices; free-form input is added by the client."
        )
    }
}

/// Visible result of an unanswered question. The model may continue.
pub fn unanswered(wait_ms: f64) -> Value {
    json!({"answered":false,"reason":timeout_message(wait_ms)})
}

/// Result of a user withdrawal. The tool succeeds and the turn ends.
pub fn withdrawn() -> Value {
    json!({"aborted":true})
}

impl InputSettlement {
    /// If the deadline and caller both cancelled, cancellation of the caller takes precedence.
    pub fn observe<E>(
        abort: bool,
        deadline: impl FnOnce() -> Result<bool, E>,
        parent: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Self, E> {
        Ok(input_settlement(abort, abort && deadline()? && !parent()?))
    }

    /// The wait is accounted before validating a live response.
    pub const fn status(self) -> &'static str {
        if self.interrupted() { "aborted" } else { "success" }
    }

    /// A response invalidates an earlier completion, even before validation.
    pub const fn clears_draft(self) -> bool {
        matches!(self, Self::Answered)
    }

    /// User withdrawal is final. A timeout leaves the run live.
    pub const fn concludes(self) -> bool {
        matches!(self, Self::Aborted)
    }

    /// The wait ended without an answer.
    pub const fn interrupted(self) -> bool {
        !matches!(self, Self::Answered)
    }

    /// Standalone tool payload. None uses the live response supplied by the broker.
    pub fn payload(self, wait_ms: f64) -> Option<Value> {
        match self {
            Self::Aborted => Some(withdrawn()),
            Self::Timeout => Some(unanswered(wait_ms)),
            Self::Answered => None,
        }
    }
}

/// Account for a failed request under its actual cancellation status.
pub fn failure_status(cancelled: bool) -> &'static str {
    if cancelled { "aborted" } else { "error" }
}
