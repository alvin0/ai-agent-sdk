use crate::io::bridge::{PolicyResult, policy_fault};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(tag = "action", content = "input", rename_all = "camelCase")]
enum Step {
    Install(u32),
    Setup {
        routes: Vec<String>,
        active: Vec<String>,
        embedding: bool,
        status: SetupStatus,
    },
    SetupFailure {
        embedding: bool,
        active: bool,
        cleanup: bool,
    },
    ActivationFailure {
        id: String,
        code: String,
        aborted: bool,
        count: u32,
    },
    Cleanup {
        embedding: bool,
        count: u32,
        callback: bool,
        expired: bool,
    },
    Claims {
        #[serde(default)]
        replacing: bool,
        routes: Vec<Value>,
        occupied: HashSet<String>,
        allowed: HashSet<String>,
    },
    CloseRow {
        id: String,
        code: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SetupStatus {
    Ready,
    Async,
    Invalid,
}

/// Derive setup, registration and rollback actions from the captured provider facts.
pub(super) fn dispatch(input: &Value) -> PolicyResult {
    let command = serde_json::from_value(input.clone())
        .map_err(|_| policy_fault("Error", "Invalid provider activation operation"))?;
    match command {
        Step::Install(count) => Ok(json!((0..count).collect::<Vec<_>>())),
        Step::Setup {
            routes,
            active,
            embedding,
            status,
        } => setup(routes, active, embedding, status),
        Step::SetupFailure {
            embedding,
            active,
            cleanup,
        } => Ok(json!(cleanup || embedding && active)),
        Step::ActivationFailure {
            id,
            code,
            aborted,
            count,
        } => Ok(rollback(id, &code, aborted, count)),
        Step::Cleanup {
            embedding,
            count,
            callback,
            expired,
        } => {
            let releases = if embedding { count } else { 0 };
            Ok(json!({
                "release": reverse(releases),
                "invoke": callback && !expired,
                "timeout": (callback || embedding) && expired,
            }))
        }
        Step::Claims {
            replacing,
            routes,
            occupied,
            allowed,
        } => claims(routes, occupied, &allowed, replacing),
        Step::CloseRow { id, code } => Ok(close_row(id, code)),
    }
}

fn setup(routes: Vec<String>, active: Vec<String>, embedding: bool, status: SetupStatus) -> PolicyResult {
    match status {
        SetupStatus::Async => return Ok(json!("async")),
        SetupStatus::Invalid => return Err(policy_fault("Error", "Invalid provider setup result")),
        SetupStatus::Ready => (),
    }
    let covered = routes.iter().all(|route| active.contains(route));
    Ok(self::covered(covered && (embedding || routes.len() == active.len())))
}

pub(super) fn covered(exact: bool) -> Value {
    json!(if exact { "ready" } else { "claims" })
}

fn claims(
    routes: Vec<Value>,
    mut occupied: HashSet<String>,
    allowed: &HashSet<String>,
    replacing: bool,
) -> PolicyResult {
    if super::registry::installation::check_claim(routes.len(), replacing).is_err() {
        return Ok(Value::Bool(false));
    }
    for route in &routes {
        let route = super::bounded_text(route, 256)
            .ok_or_else(|| policy_fault("TypeError", "Invalid bounded composition text"))?;
        if !allowed.contains(route) || !occupied.insert(route.to_owned()) {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn reverse(count: u32) -> Vec<u32> {
    (0..count).rev().collect()
}

fn rollback(id: String, code: &str, aborted: bool, count: u32) -> Value {
    let reason = if aborted {
        "aborted"
    } else if code == "CAPABILITY_STARTUP_TIMEOUT" {
        "timed-out"
    } else {
        "failed"
    };
    let code = if aborted { "CAPABILITY_STARTUP_ABORTED" } else { code };
    json!({"order": reverse(count), "failure":{
        "failureCode": code, "stage": "provider-setup", "reason": reason,
        "component": {"kind": "provider-plugin", "id": id},
    }})
}

fn close_row(id: String, code: Option<String>) -> Value {
    let mut row = json!({"kind": "provider-registration", "id": id, "status": "closed"});
    if let Some(code) = code {
        let status = if code == "CAPABILITY_CLEANUP_TIMEOUT" {
            "timed-out"
        } else {
            "failed"
        };
        if let Some(fields) = row.as_object_mut() {
            fields.insert("status".into(), json!(status));
            fields.insert("error".into(), json!({
                "code": code, "stage": "provider-cleanup", "message": "Provider cleanup did not complete synchronously",
            }));
        }
    }
    row
}
