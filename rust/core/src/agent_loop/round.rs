//! History projection and finish precedence for a model round.

use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub(crate) enum ProjectionSlot {
    Proposed(usize),
    Current(usize),
}

pub(crate) fn project_slots<E>(
    original: &HashSet<&str>,
    current: &[&str],
    proposed: &[&str],
    mut is_app: impl FnMut(usize) -> Result<bool, E>,
) -> Result<Vec<ProjectionSlot>, E> {
    use ProjectionSlot::{Current, Proposed};
    let live: HashSet<_> = current.iter().copied().collect();
    let proposals: HashMap<_, _> = proposed.iter().enumerate().map(|(slot, id)| (*id, slot)).collect();
    let mut output = Vec::with_capacity(proposed.len() + current.len());
    if original.is_subset(&live) {
        output.extend((0..proposed.len()).map(Proposed));
        output.extend(
            current
                .iter()
                .enumerate()
                .filter(|(_, id)| !original.contains(*id) && !proposals.contains_key(*id))
                .map(|(slot, _)| Current(slot)),
        );
    } else {
        for (slot, id) in proposed.iter().enumerate() {
            if !original.contains(id) && !live.contains(id) && is_app(slot)? {
                output.push(Proposed(slot));
            }
        }
        for (slot, id) in current.iter().enumerate() {
            if let Some(slot) = proposals.get(id) {
                output.push(Proposed(*slot));
            } else if !original.contains(id) {
                output.push(Current(slot));
            }
        }
    }
    Ok(output)
}

pub fn project(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let original: HashSet<_> = strings(input.get("original")).collect();
    let current: Vec<_> = strings(input.get("current")).collect();
    let proposed: Vec<_> = strings(input.get("proposed")).collect();
    let output = project_slots(&original, &current, &proposed, |slot| {
        host("app", json!(slot)).map(|reply| reply == true)
    })?;
    Ok(Value::Array(
        output
            .into_iter()
            .map(|slot| match slot {
                ProjectionSlot::Proposed(index) => json!(["proposed", index]),
                ProjectionSlot::Current(index) => json!(["current", index]),
            })
            .collect(),
    ))
}

fn strings(input: Option<&Value>) -> impl Iterator<Item = &str> {
    input
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

pub(crate) fn duplicate_call_notice<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    let quoted = ids
        .into_iter()
        .map(|id| format!("'{id}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        concat!(
            "You reused the tool-call id {}. A result pairs to exactly one call, so the repeat was not run and only ",
            "the first call of that id has a result. Give every call its own id, and call again if you still need ",
            "what the dropped one would have done."
        ),
        quoted
    )
}

pub fn finish(input: &Value) -> Value {
    match input.get("kind").and_then(Value::as_str) {
        Some("error" | "aborted") => json!("provider"),
        _ if input.get("invalid") == Some(&Value::Bool(true)) => json!("invalid"),
        _ if input.get("stripped") == Some(&Value::Bool(true)) => json!("stop"),
        _ => json!("provider"),
    }
}

use crate::io::{AbortSignal, Host, bridge::callback_error};

/// Compose one round from host-owned requests, streams, and messages.
pub async fn run(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    let call = async |effect: &str| host.call(effect, Value::Null, signal).await.map_err(callback_error);
    if call("stopped").await? == true {
        return Ok(Value::Null);
    }
    let reject = call("beforeStep").await? == true;
    if call("stopped").await? == true {
        return Ok(Value::Null);
    }
    if reject {
        return call("rejected").await;
    }
    call("project").await?;
    if call("checkpoint").await? == true {
        return Ok(Value::Null);
    }
    if call("stopped").await? == true {
        return call("releaseBoundary").await;
    }
    call("startRound").await?;
    call("streamRound").await?;
    call("finishRound").await
}
