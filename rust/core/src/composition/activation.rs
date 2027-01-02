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
        Step::CloseRow { id, code } => Ok(json!(ComponentCloseReport::provider(id, code))),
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

/// Terminal state of a registered component.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComponentCloseStatus {
    /// All cleanup hooks returned normally.
    Closed,
    /// At least one cleanup failed.
    Failed,
    /// The cleanup deadline elapsed.
    TimedOut,
}

/// A public cleanup diagnostic. No details of private member callbacks escape.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ComponentCloseError {
    /// Stable SDK failure code.
    pub code: String,
    /// Where cleanup failed.
    pub stage: &'static str,
    /// Application-independent diagnostic.
    pub message: &'static str,
}

/// Result for one public component, shared by every caller of close.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ComponentCloseReport {
    /// Component category, currently provider-registration.
    pub kind: &'static str,
    /// Opaque id in installation order, independent of the provider's private name.
    pub id: String,
    /// Result of releasing the registration.
    pub status: ComponentCloseStatus,
    /// Absent after a successful cleanup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ComponentCloseError>,
}

impl ComponentCloseReport {
    fn provider(id: String, code: Option<String>) -> Self {
        let status = match code.as_deref() {
            None => ComponentCloseStatus::Closed,
            Some("CAPABILITY_CLEANUP_TIMEOUT") => ComponentCloseStatus::TimedOut,
            Some(_) => ComponentCloseStatus::Failed,
        };
        Self {
            kind: "provider-registration",
            id,
            status,
            error: code.map(|code| ComponentCloseError {
                code,
                stage: "provider-cleanup",
                message: "Provider cleanup did not complete synchronously",
            }),
        }
    }

    /// Release private registrations in reverse, retaining one result per public provider.
    pub fn release<T, E>(groups: Vec<Vec<T>>, mut cleanup: impl FnMut(T) -> Result<(), E>) -> Vec<Self> {
        groups
            .into_iter()
            .enumerate()
            .rev()
            .map(|(index, registrations)| {
                let failures = super::failover::plugin::dispose(registrations, &mut cleanup);
                let code = (!failures.is_empty()).then(|| "CAPABILITY_CLEANUP_FAILED".to_owned());
                Self::provider(format!("provider-{index}"), code)
            })
            .collect()
    }
}
