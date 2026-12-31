use crate::{
    io::bridge::policy::{Effect, Fault},
    js_text::is_js_whitespace,
};
use serde_json::{Value, json};

pub(crate) const REJECTED: &str = concat!(
    "Review the tool results, then call submit_result exactly once without substantive ",
    "sibling tools. This batch has no accepted self-check.",
);
pub(crate) const ARGUMENTS: &str = "submit_result arguments must be an object";
#[cfg(feature = "js-glue")]
pub(crate) const RESULT: &str = "submit_result result must be an object";
pub(crate) const SUMMARY: &str = "summary must be a non-empty string";
pub(crate) const EVIDENCE: &str = "evidence must be an array of non-empty strings";

pub(crate) fn accepted(draft: bool) -> &'static str {
    if draft {
        super::control_text::ACCEPT_DRAFT
    } else {
        super::control_text::ACCEPT
    }
}

pub(crate) struct Decision<T> {
    pub(crate) instruction: &'static str,
    pub(crate) submission: Option<T>,
}

/// A refusal never observes the submitted fields or queries the current draft.
pub(crate) fn decide<T, E>(eligible: bool, read: impl FnOnce() -> Result<(T, bool), E>) -> Result<Decision<T>, E> {
    if !eligible {
        return Ok(Decision {
            instruction: REJECTED,
            submission: None,
        });
    }
    let (submission, draft) = read()?;
    Ok(Decision {
        instruction: accepted(draft),
        submission: Some(submission),
    })
}

fn nonempty(value: Value) -> Option<String> {
    match value {
        Value::String(text) if text.encode_utf16().any(|unit| !is_js_whitespace(unit)) => Some(text),
        _ => None,
    }
}

/// Validate the summary first, then stream the evidence, skipping holes in a sparse array.
fn checked<I, E>(
    summary: Option<Value>,
    items: impl FnOnce() -> Result<Option<I>, E>,
    mut retain: impl FnMut(String),
    fault: impl Fn(&'static str) -> E,
) -> Result<String, E>
where
    I: Iterator<Item = Result<Option<Value>, E>>,
{
    let summary = summary.and_then(nonempty).ok_or_else(|| fault(SUMMARY))?;
    for item in items()?.ok_or_else(|| fault(EVIDENCE))? {
        if let Some(value) = item? {
            retain(nonempty(value).ok_or_else(|| fault(EVIDENCE))?);
        }
    }
    Ok(summary)
}

pub(crate) fn fields(input: Value) -> Result<(String, Vec<String>), &'static str> {
    let Value::Object(mut object) = input else {
        return Err(ARGUMENTS);
    };
    let mut evidence = Vec::new();
    let summary = checked(
        object.remove("summary"),
        || {
            Ok(match object.remove("evidence") {
                Some(Value::Array(items)) => Some(items.into_iter().map(|item| Ok(Some(item)))),
                _ => None,
            })
        },
        |item| evidence.push(item),
        |message| message,
    )?;
    Ok((summary, evidence))
}

/// The engine already supplies the selected batch. A history-backed tool reads it on demand.
pub(crate) type LatestCalls = (&'static str, &'static str);

const REQUIRED: u8 = 1;

/// A duplicate submission must not observe the settings of other tools.
pub(crate) fn review<T, E>(
    latest: impl FnOnce(LatestCalls) -> Result<T, E>,
    count: impl FnOnce(&T) -> Result<Option<f64>, E>,
    mut substantive: impl FnMut(&T) -> Result<bool, E>,
) -> Result<bool, E> {
    let calls = latest((crate::agent_mode::answer::marker::ASSISTANT, "tool-call"))?;
    let exact = count(&calls)? == Some(f64::from(REQUIRED));
    crate::agent_mode::submission_allowed(|fact| {
        let accepted = if fact == crate::agent_mode::Fact::ExactlyOneSubmission {
            exact
        } else {
            !substantive(&calls)?
        };
        Ok(f64::from(u8::from(accepted)))
    })
}

pub(crate) fn substantive<E>(self_check: bool, exempt: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(!self_check && !exempt()?)
}

/// The callback is lazy so a duplicate submission never reads sibling tool settings.
pub(crate) fn isolated<C, E>(
    calls: impl Iterator<Item = C> + Clone,
    submitted: impl Fn(&C) -> bool,
    mut exempt: impl FnMut(C) -> Result<bool, E>,
) -> Result<bool, E> {
    review(
        |_| Ok(calls),
        |calls| {
            Ok(u32::try_from(calls.clone().filter(&submitted).count())
                .ok()
                .map(f64::from))
        },
        |calls| {
            for call in calls.clone() {
                if substantive(submitted(&call), || exempt(call))? {
                    return Ok(true);
                }
            }
            Ok(false)
        },
    )
}

/// Validate a self-check without requiring the host to copy, eagerly enumerate or flatten a sparse array.
pub fn validate(root: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if root != true {
        return Err(Fault::new("Error", ARGUMENTS));
    }
    let summary = if host("summaryIsString", Value::Null)? == true {
        Some(host("summary", Value::Null)?)
    } else {
        None
    };
    let items = move || {
        if host("evidenceIsArray", Value::Null)? != true {
            return Ok(None);
        }
        let length = host("evidenceLength", Value::Null)?
            .as_f64()
            .unwrap_or_default()
            .trunc();
        let indices = (0..u32::MAX).take_while(move |&index| f64::from(index) < length);
        Ok(Some(indices.map(move |index| {
            let item = host("evidenceItem", json!(index))?;
            Ok((item != true).then_some(item))
        })))
    };
    checked(summary, items, drop, |message| Fault::new("Error", message))?;
    Ok(Value::Null)
}
