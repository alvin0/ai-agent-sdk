//! Report failed batch admissions before creating worker identities.
use super::{ManagedFault, TeamRun, timeline::SpawnRejection};
use crate::run_engine::session::managed_request::Context;
use crate::{
    js_json_utf16::{from_units, units},
    run_engine::session::Stamp,
};
use serde_json::Value;

pub(super) fn reason(error: &ManagedFault) -> SpawnRejection {
    let code = match error {
        ManagedFault::Argument { code, .. } | ManagedFault::Roster { code, .. } => *code,
        ManagedFault::Wire(_) => return SpawnRejection::Invalid,
    };
    match code {
        "TEAM_SPAWN_ABORTED" => SpawnRejection::Aborted,
        "TEAM_CAPACITY" => SpawnRejection::Capacity,
        "TEAM_BATCH_QUEUE_LIMIT" => SpawnRejection::Queue,
        "TEAM_WORKER_ALREADY_EXISTS" | "TEAM_DUPLICATE_WORKER" => SpawnRejection::Duplicate,
        _ => SpawnRejection::Invalid,
    }
}

pub(super) struct Attempt {
    name: String,
    context: Context,
}

pub(super) fn attempted(team: &TeamRun, value: &Value) -> Vec<Attempt> {
    let Some(owner) = team.managed.as_ref().filter(|owner| owner.timeline.observing()) else {
        return Vec::new();
    };
    value
        .get("tasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| attempt(owner, item))
        .collect()
}

pub(super) fn single(team: &TeamRun, item: &Value) -> Option<Attempt> {
    team.managed
        .as_ref()
        .filter(|owner| owner.timeline.observing())
        .map(|owner| attempt(owner, item))
}

fn attempt(owner: &super::coordinator::Coordinator, item: &Value) -> Attempt {
    let name = item.get("name").and_then(Value::as_str).unwrap_or("<unresolved>");
    Attempt {
        name: from_units(units(name).into_iter().take(128)),
        context: owner.refused_spawn_context(
            item.get("role").and_then(Value::as_str),
            item.get("context").and_then(Value::as_str),
        ),
    }
}

impl TeamRun {
    pub(super) fn publish_spawn_refusal(&mut self, input: &str, error: ManagedFault) -> Result<String, ManagedFault> {
        use crate::run_engine::wire::{WireFault, decode, encode};
        let reason = reason(&error);
        let (code, message, argument) = match error {
            ManagedFault::Argument { code, message } => (code, message, true),
            ManagedFault::Roster { code, message } => (code, message, false),
            ManagedFault::Wire(WireFault::Input(error)) => ("TEAM_INVALID_SPAWN", error.to_string(), true),
            other => return Err(other),
        };
        #[derive(serde::Deserialize)]
        struct Attempted {
            stamp: Stamp,
            request: Value,
        }
        let mut timeline = None;
        if self.managed.as_ref().is_some_and(|owner| owner.timeline.observing())
            && let Ok(Attempted { stamp, request }) = decode(input)
        {
            let packet = serde_json::json!({"tasks":[request]});
            self.reject_batch(attempted(self, &packet), reason, &stamp);
            if let Some(owner) = &mut self.managed {
                timeline = owner.take_timeline()?;
            }
        }
        Ok(encode(&refusal(code, message, argument, timeline))?)
    }

    pub(super) fn reject_batch(&mut self, attempts: Vec<Attempt>, reason: SpawnRejection, stamp: &Stamp) {
        if let Some(owner) = self.managed.as_mut() {
            let (running, limit) = owner.observation_capacity();
            let preparing = owner.timeline.preparing_workers();
            for Attempt { name, context } in attempts {
                owner.timeline.reject_attempt(
                    (name, context, reason),
                    (running.saturating_sub(preparing), preparing, limit),
                    stamp,
                );
            }
        }
    }
}

/// A refused spawn carries the same host diagnostic before and after reservation.
#[derive(serde::Serialize)]
pub(super) struct Refusal {
    fault: Diagnostic,
    timeline: Option<Box<serde_json::value::RawValue>>,
}

#[derive(serde::Serialize)]
struct Diagnostic {
    code: &'static str,
    message: String,
    argument: bool,
    name: &'static str,
    abort: bool,
}

/// Bind cancellation to the original caller signal before materializing an error.
pub(super) fn refusal(
    code: &'static str,
    message: String,
    argument: bool,
    timeline: Option<Box<serde_json::value::RawValue>>,
) -> Refusal {
    let abort = code == "TEAM_SPAWN_ABORTED";
    let name = if argument && !abort { "TypeError" } else { "Error" };
    Refusal {
        fault: Diagnostic {
            code,
            message,
            argument,
            name,
            abort,
        },
        timeline,
    }
}

impl Refusal {
    pub(super) fn into_fault(self) -> super::ManagedFault {
        let Diagnostic {
            code,
            message,
            argument,
            ..
        } = self.fault;
        if argument {
            super::ManagedFault::Argument { code, message }
        } else {
            super::ManagedFault::Roster { code, message }
        }
    }
}
