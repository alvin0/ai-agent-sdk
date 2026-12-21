use serde_json::Value;

use crate::io::bridge::{PolicyEffect, PolicyResult};

pub(super) fn install(host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("stage", Value::Null)?;
    host("setup", Value::Null)?;
    if let Err(error) = host("prepare", Value::Null) {
        return host("rollback", error);
    }
    host("commit", Value::Null)?;
    host("notify", Value::Null)?;
    Ok(Value::Null)
}

pub(super) fn uninstall(host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("remove", Value::Null)?;
    host("notify", Value::Null)?;
    host("cleanup", Value::Null)
}

pub(super) fn staged_conflict(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let occupied = input
        .as_array()
        .into_iter()
        .flatten()
        .collect::<std::collections::HashSet<_>>();
    loop {
        let route = host("next", Value::Null)?;
        if route.is_null() {
            return Ok(Value::Bool(false));
        }
        if occupied.contains(&route) {
            return Ok(Value::Bool(true));
        }
    }
}
