//! The public rules of the team options, in the order in which they are checked.
use super::validation::validate;
use crate::{entry_snapshot::Node, io::bridge::policy::Fault};
use serde_json::{Value, json};

const PROGRESS: [&str; 7] = [
    "minIntervalMs",
    "maxIntervalMs",
    "maxDurationMs",
    "maxReports",
    "stalledIntervals",
    "stallFloorMs",
    "maxConsecutiveFailures",
];

/// Check a count that the caller can leave out.
pub(super) fn count(value: Option<&Value>, label: &str) -> Result<(), Fault> {
    value.map_or(Ok(()), |value| {
        validate(&json!({"kind":"positive", "label":label, "value":value})).map(drop)
    })
}

pub(super) fn timeout(value: Option<&Value>) -> Result<(), Fault> {
    value.map_or(Ok(()), |value| crate::leaf::timeout(&json!({"value":value})).map(drop))
}

fn progress(limits: &Node) -> Result<(), Fault> {
    let added = limits.own_keys().filter(|key| !PROGRESS.contains(key));
    for key in PROGRESS.into_iter().chain(added) {
        let valid = |value: &Value| value.as_u64().is_some_and(|n| (1..=2_147_483_647).contains(&n));
        if limits.own_keys().any(|own| own == key) && !limits.get(key).is_some_and(valid) {
            return Err(Fault::new(
                "TypeError",
                format!("{key} must be a positive timer-safe integer"),
            ));
        }
    }
    let interval = |key, default| limits.get(key).and_then(Value::as_u64).unwrap_or(default);
    if interval("minIntervalMs", 5_000) > interval("maxIntervalMs", 600_000) {
        return Err(Fault::new("TypeError", "minIntervalMs exceeds maxIntervalMs"));
    }
    Ok(())
}

/// Check the options that belong to the managed team itself. The checks of its
/// roles, its shared team and its queue follow.
pub(crate) fn managed(root: &Node, updates: Option<&Node>) -> Result<(), Fault> {
    count(root.get("maxWorkers"), "maxWorkers")?;
    let report = root.get("maxDependencyReportBytes");
    count(report, "maxDependencyReportBytes")?;
    if report.and_then(Value::as_u64).is_some_and(|bytes| bytes < 4) {
        return Err(Fault::new("TypeError", "maxDependencyReportBytes must be at least 4"));
    }
    for label in ["maxRetainedWorkers", "maxTaskBytes", "maxSpecialtyBytes"] {
        count(root.get(label), label)?;
    }
    timeout(root.get("workerTimeoutMs"))?;
    timeout(root.get("observerTimeoutMs"))?;
    timeout(root.get("spawnTimeoutMs"))?;
    updates.map_or(Ok(()), progress)?;
    count(root.get("maxPendingInputs"), "maxPendingInputs")?;
    root.get("leadDescription").map_or(Ok(()), |value| {
        validate(&json!({"kind":"text", "label":"member description", "value":value})).map(drop)
    })
}

pub(crate) fn lead_name(value: &Value) -> Result<(), Fault> {
    validate(&json!({"kind":"name", "label":"managed agent name", "value":value})).map(drop)
}
