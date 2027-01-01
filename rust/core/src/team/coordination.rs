pub mod control;
pub(crate) mod join;
pub mod leases;
mod reservation;
use crate::{
    interop::WaitGraph,
    io::bridge::{PolicyEffect, PolicyResult, policy_fault, run_policy},
    js_json_utf16::units,
};
pub use reservation::WaitReservation;
use serde_json::{Value, json};
use std::cell::RefCell;

pub(crate) const CYCLE: &str = "wait_agents would create a coordination cycle";

pub fn apply(
    graph: &RefCell<WaitGraph>,
    operation: &str,
    input: &str,
    effect: impl FnMut(&str, &str) -> Result<String, String>,
) -> serde_json::Result<String> {
    run_policy(operation, input, effect, |operation, input, host| {
        command(graph, operation, input, host)
    })
}

pub fn command(
    graph: &RefCell<WaitGraph>,
    operation: &str,
    input: &Value,
    host: &mut PolicyEffect<'_>,
) -> PolicyResult {
    let sender = input.get("sender").and_then(Value::as_str).map(units);
    let values = input
        .get("targets")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let targets = values.iter().filter_map(Value::as_str).map(units).collect::<Vec<_>>();
    match operation {
        "begin" => {
            for value in values {
                host("address", value.clone())?;
                if let (Some(sender), Some(target)) = (sender.as_ref(), value.as_str())
                    && graph.borrow().would_cycle(sender, &units(target))
                {
                    return Err(json!({ "name": "AgentSdkError", "code": "TEAM_WAIT_CYCLE",
                        "message": crate::team::coordination::CYCLE }));
                }
            }
            if let Some(sender) = sender {
                let mut graph = graph.borrow_mut();
                for target in targets {
                    graph.hold(&sender, &target);
                }
            }
        }
        "end" => {
            if let Some(sender) = sender {
                let mut graph = graph.borrow_mut();
                for target in targets {
                    graph.release(&sender, &target);
                }
            }
        }
        "clear" => graph.borrow_mut().clear(),
        _ => {
            return Err(policy_fault("TypeError", "Unknown team coordination operation"));
        }
    }
    Ok(Value::Null)
}

pub(crate) fn managed_producer(producer: Option<&str>) -> bool {
    matches!(producer, Some("managed-team" | "managed-team-settlement"))
}

/// Preserve the host's short circuit when a source or producer has a live getter.
pub fn notice<M, E>(
    role: Option<&str>,
    source: impl FnOnce() -> Result<M, E>,
    field: impl Fn(&M, &'static str) -> Result<Option<String>, E>,
) -> Result<bool, E> {
    if role != Some("user") {
        return Ok(false);
    }
    let source = source()?;
    Ok(field(&source, "kind")?.as_deref() == Some("app") && managed_producer(field(&source, "producer")?.as_deref()))
}

/// Bind the source ids only when a step proceeds with its own projected messages.
pub fn bind_sources<E>(kind: Option<&str>, has_projection: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(kind == Some("proceed") && has_projection()?)
}

pub(crate) fn wait_error<E>(lead: bool, queued: impl FnOnce() -> Result<bool, E>) -> Result<Option<&'static str>, E> {
    Ok((!lead && queued()?).then_some("cannot peer-wait on a queued worker; return work to the lead"))
}

/// Disposition of an idle lead's wake after an observer had a chance to start a run.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum WakeOutcome {
    /// Another run is already reading the pending messages.
    WaitForLead,
    /// Pass cancellation to the caller.
    Interrupted,
    /// A team-owned cancellation does not fail the caller's invocation.
    Suppressed,
    /// Publish success or a synthesis failure.
    Synthesize,
}

impl WakeOutcome {
    /// Sample the reentrant state only on an unexpected failure.
    pub fn resolve<E>(
        caller_aborted: bool,
        team_aborted: impl FnOnce() -> Result<bool, E>,
        failed: bool,
        lead_running: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Self, E> {
        if caller_aborted {
            return Ok(Self::Interrupted);
        }
        if team_aborted()? {
            return Ok(Self::Suppressed);
        }
        if failed && lead_running()? {
            return Ok(Self::WaitForLead);
        }
        Ok(Self::Synthesize)
    }

    /// True when a cancellation terminates this wake.
    pub const fn cancelled(self) -> bool {
        matches!(self, Self::Interrupted | Self::Suppressed)
    }
}

/// An observer can synchronously cancel the lead before it starts reading.
pub fn wake_admission(cancelled: bool) -> Result<(), &'static str> {
    if cancelled {
        return Err("The run of the lead was cancelled");
    }
    Ok(())
}

/// A terminal member event is either a response, a failure after starting or a cancellation.
pub(crate) fn terminal_event(started: bool, cancelled: bool, failed: bool) -> Option<&'static str> {
    match (started, cancelled, failed) {
        (_, true, _) => Some("member-run-cancelled"),
        (true, false, true) => Some("member-run-error"),
        (true, false, false) => Some("member-run-end"),
        (false, false, _) => None,
    }
}

/// An explicit wake advances the member's sequence once, even if the host coalesces the run.
pub fn next_wake(requested: Option<f64>) -> f64 {
    requested.unwrap_or_default() + 1.0
}

/// Default reason for an explicit wake.
pub const HOST_WAKE: &str = "host";
/// A follow-up targets the next turn of the recipient.
pub const FOLLOW_UP: &str = "wakeup";
/// Steering interrupts the previous request for user input.
pub const STEERED: &str = "user input steered into the active turn";

/// A wait over a frozen batch has already captured its targets and owns its wait barrier.
#[derive(Clone, Copy)]
pub enum WaitOwner {
    /// Use the live wait graph, including its idle barrier and retained outcomes.
    Team,
    /// Skip recapture and use the supplied idle barrier.
    Batch,
}

impl WaitOwner {
    /// Select the source of the wait and its capture policy.
    pub const fn new(batch: bool) -> Self {
        if batch { Self::Batch } else { Self::Team }
    }

    /// By default, results survive a live capture but a batch cannot claim them twice.
    pub const fn retain(self) -> bool {
        matches!(self, Self::Team)
    }
}

/// Release becomes visible on the first successful slot transition.
pub const fn slot_event(changed: bool) -> Option<&'static str> {
    if changed { Some("slot-released") } else { None }
}

/// Immediate effects of a steering request. A failed injection stops before notification.
pub(crate) enum Steer<T> {
    StopProgress,
    Inject(T),
    Interrupt,
    Wake,
}

pub(crate) const ACCEPTED: bool = true;

pub(crate) fn steer<T, E>(input: T, mut apply: impl FnMut(Steer<T>) -> Result<(), E>) -> Result<bool, E> {
    apply(Steer::StopProgress)?;
    apply(Steer::Inject(input))?;
    apply(Steer::Interrupt)?;
    apply(Steer::Wake)?;
    Ok(ACCEPTED)
}

pub(crate) fn synthesis_failure(message: &str) -> String {
    format!("Lead synthesis failed: {message}")
}
