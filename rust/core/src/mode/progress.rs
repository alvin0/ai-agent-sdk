use crate::{
    agent_mode::{Fact, ProgressDecision, progress_decision},
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

const SUBMISSION: &str = "submit_result";

pub fn progress(kind: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match kind.as_str() {
        Some("step-start") => host("resetStep", Value::Null),
        Some("tool-result") => {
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
        Some("step-end") => {
            if host("hasCandidate", Value::Null)? == true && submissions_valid(host)? {
                host("commitSubmission", Value::Null)?;
            }
            Ok(Value::Null)
        }
        _ => Ok(Value::Null),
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
