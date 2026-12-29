//! One absolute deadline. Caller cancellation takes priority even when the timer fires first.
use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Aborted,
    TimedOut,
    Failed,
}

impl Failure {
    fn name(self) -> &'static str {
        match self {
            Self::Aborted => "aborted",
            Self::TimedOut => "timed-out",
            Self::Failed => "failed",
        }
    }

    fn fault(self) -> Value {
        policy_fault("BoundaryFailure", self.name())
    }
}

#[derive(Clone, Copy)]
struct Deadline(f64);

enum Probe {
    Scope,
    Clock,
    Reject(Failure),
}

impl Deadline {
    fn admit(self, now: f64, caller: bool) -> Result<f64, Failure> {
        let remaining = self.0 - now;
        if caller {
            return Err(Failure::Aborted);
        }
        if !remaining.is_finite() || remaining <= 0.0 {
            return Err(Failure::TimedOut);
        }
        Ok(remaining.ceil())
    }

    fn elapsed(self, now: f64) -> bool {
        now >= self.0
    }

    fn failure(self, caller: bool, scope: Option<bool>, now: Option<f64>) -> Probe {
        if caller {
            return Probe::Reject(Failure::Aborted);
        }
        match (scope, now) {
            (None, _) => Probe::Scope,
            (Some(true), _) => Probe::Reject(Failure::TimedOut),
            (Some(false), None) => Probe::Clock,
            (_, Some(now)) if self.elapsed(now) => Probe::Reject(Failure::TimedOut),
            _ => Probe::Reject(Failure::Failed),
        }
    }

    fn rejection(self, input: &Value) -> Value {
        let caller = input.get(2).and_then(Value::as_bool) == Some(true);
        let scope = input.get(3).and_then(Value::as_bool);
        let now = input.get(4).map(number);
        match self.failure(caller, scope, now) {
            Probe::Scope => json!("scope"),
            Probe::Clock => json!("clock"),
            Probe::Reject(reason) => json!({"reason":reason.name(),"sanitize":reason == Failure::Failed}),
        }
    }
}

pub(super) fn dispatch(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let deadline = Deadline(number(input.get(1).unwrap_or(&Value::Null)));
    let action = input.get(0).and_then(Value::as_str);
    let now = || number(input.get(2).unwrap_or(&Value::Null));
    match action {
        Some("open") => {
            let caller = input.get(3).and_then(Value::as_bool) == Some(true);
            Ok(json!(deadline.admit(now(), caller).map_err(Failure::fault)?))
        }
        Some("sample") => Ok(json!({ "cancel": deadline.elapsed(now()) })),
        Some("rejection") => Ok(deadline.rejection(input)),
        _ => recorded_step(action, deadline, host),
    }
}

// The recording protocol supplies samples on demand. Use the same transitions as the live driver.
fn recorded_step(action: Option<&str>, deadline: Deadline, host: &mut PolicyEffect<'_>) -> PolicyResult {
    match action {
        Some("admit") => {
            let timeout = deadline.admit(clock(host)?, flag(host, "callerAborted")?);
            Ok(json!(timeout.map_err(Failure::fault)?))
        }
        Some("check") => {
            if deadline.elapsed(clock(host)?) {
                host("cancel", Value::Null)?;
            }
            if flag(host, "scopeAborted")? {
                return Err(reason(deadline, host)?.fault());
            }
            Ok(Value::Null)
        }
        Some("reason") => Ok(json!(reason(deadline, host)?.name())),
        _ => Err(policy_fault("Error", "Unknown deadline transition")),
    }
}

fn reason(deadline: Deadline, host: &mut PolicyEffect<'_>) -> Result<Failure, Value> {
    let caller = flag(host, "callerAborted")?;
    let (mut scope, mut now) = (None, None);
    loop {
        match deadline.failure(caller, scope, now) {
            Probe::Scope => scope = Some(flag(host, "scopeAborted")?),
            Probe::Clock => now = Some(clock(host)?),
            Probe::Reject(reason) => return Ok(reason),
        }
    }
}

fn clock(host: &mut PolicyEffect<'_>) -> Result<f64, Value> {
    host("clock", Value::Null).map(|value| number(&value))
}

fn number(value: &Value) -> f64 {
    value.as_str().and_then(|text| text.parse().ok()).unwrap_or(f64::NAN)
}

fn flag(host: &mut PolicyEffect<'_>, effect: &str) -> Result<bool, Value> {
    Ok(host(effect, Value::Null)? == true)
}
