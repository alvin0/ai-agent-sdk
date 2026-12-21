use std::collections::HashMap;

use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

pub(super) fn plan(host: &mut PolicyEffect<'_>, input: &Value) -> PolicyResult {
    let mut paths = HashMap::new();
    let mut rows = Vec::new();
    while let Some(path) = host("nextDeclared", json!(!rows.is_empty()))?.as_str() {
        if paths.insert(path.to_owned(), rows.len()).is_some() {
            let id = host("skillId", Value::Null)?;
            let id = id.as_str().unwrap_or_default();
            return Err(policy_fault(
                "TypeError",
                format!("skill '{id}' has duplicate resource '{path}'"),
            ));
        }
        rows.push(json!([false, rows.len()]));
    }
    let resources = input
        .as_array()
        .ok_or_else(|| policy_fault("TypeError", "Invalid resource keys"))?;
    for (index, path) in resources.iter().enumerate() {
        let path = path
            .as_str()
            .ok_or_else(|| policy_fault("TypeError", "Invalid resource key"))?;
        let row = json!([true, index]);
        if let Some(position) = paths.get(path).and_then(|position| rows.get_mut(*position)) {
            *position = row;
        } else {
            rows.push(row);
        }
    }
    // JS provides locale collation and keeps the original resource objects.
    let order = host("sort", json!(rows))?;
    let order = order
        .as_array()
        .ok_or_else(|| policy_fault("TypeError", "Invalid resource order"))?;
    let sorted = order
        .iter()
        .map(|index| {
            index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| rows.get(index))
                .cloned()
                .ok_or_else(|| policy_fault("TypeError", "Invalid resource index"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!(sorted))
}
