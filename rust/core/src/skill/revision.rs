use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

const OBJECT_LIMIT: usize = 2_048;

/// Traverse opaque pairs. The host observes identity, descriptors and child values.
pub(super) fn equal(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut pending = vec![0];
    let mut visited = 0;
    while let Some(pair) = pending.pop() {
        let relation = host("compare", json!(pair))?;
        match relation.as_str() {
            Some("equal") => continue,
            Some("different") => return Ok(Value::Bool(false)),
            Some("object") => (),
            _ => return Err(policy_fault("TypeError", "Invalid skill revision pair")),
        }
        visited += 1;
        if visited > OBJECT_LIMIT {
            return Ok(Value::Bool(false));
        }
        let children = host("children", json!(pair))?;
        let Some(children) = children.as_array() else {
            return Ok(Value::Bool(false));
        };
        pending.extend(children.iter().filter_map(Value::as_u64));
    }
    Ok(Value::Bool(true))
}
