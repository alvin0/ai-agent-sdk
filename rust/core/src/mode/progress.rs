use crate::{
    agent_mode::{Fact, ProgressDecision, progress_decision},
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

/// Only this tool can offer a completion candidate.
pub const SUBMISSION: &str = "submit_result";

/// Transitions that can change a completion candidate.
#[derive(Clone, Copy)]
pub enum ProgressEvent {
    /// Clear calls from the previous step.
    Begin,
    /// Inspect a dispatched tool.
    Tool,
    /// Validate submission against sibling calls.
    End,
}

impl ProgressEvent {
    /// Other events leave all progress state untouched.
    pub fn parse(tag: &str) -> Option<Self> {
        match tag {
            "step-start" => Some(Self::Begin),
            "tool-result" => Some(Self::Tool),
            "step-end" => Some(Self::End),
            _ => None,
        }
    }
}

pub fn progress(kind: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let Some(event) = kind.as_str().and_then(ProgressEvent::parse) else {
        return Ok(Value::Null);
    };
    advance(event, host)
}

/// Consume the next progress fact in callback order.
pub fn advance(event: ProgressEvent, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match event {
        ProgressEvent::Begin => host("resetStep", Value::Null),
        ProgressEvent::Tool => {
            if host("dispatched", Value::Null)? == true {
                host("rememberCall", Value::Null)?;
            }
            let action = progress_decision(false, |fact| read(host, fact))?;
            if action != ProgressDecision::Ignore {
                host(
                    "resetCompletion",
                    json!(action == ProgressDecision::InvalidateCompletion),
                )?;
            }
            if progress_decision(true, |fact| read(host, fact))? == ProgressDecision::Apply {
                host("captureSubmission", Value::Null)?;
            }
            Ok(Value::Null)
        }
        ProgressEvent::End => {
            if host("hasCandidate", Value::Null)? == true && submissions_valid(host)? {
                host("commitSubmission", Value::Null)?;
            }
            Ok(Value::Null)
        }
    }
}

fn read(host: &mut Effect<'_>, fact: Fact) -> Result<f64, Fault> {
    let key = match fact {
        Fact::Dispatched => "dispatched",
        Fact::IsSubmission => "isSubmission",
        Fact::CompletionExempt => "completionExempt",
        Fact::HasCompletion => "hasCompletion",
        Fact::SubmissionError => "submissionError",
        Fact::Accepted => "accepted",
        _ => return Err(Fault::new("Error", "Unknown mode progress fact")),
    };
    host(key, Value::Null).map(|value| if value == true { 1.0 } else { 0.0 })
}

fn submissions_valid(host: &mut Effect<'_>) -> Result<bool, Fault> {
    let calls = host("stepCalls", Value::Null)?;
    let Some(calls) = calls.as_array() else {
        return Ok(false);
    };
    if calls.iter().filter(|call| *call == SUBMISSION).count() != 1 {
        return Ok(false);
    }
    for (index, call) in calls.iter().enumerate() {
        if call != SUBMISSION && host("siblingExempt", json!(index))? != true {
            return Ok(false);
        }
    }
    Ok(true)
}
