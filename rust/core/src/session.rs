//! Round boundaries and the eligibility of queued session inputs.

#[path = "run_engine/session/argument_leases.rs"]
pub mod argument_leases;
pub mod limits;

use crate::io::bridge::policy::Fault;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;

/// Whether the host's pending inputs can extend the active run.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[repr(u32)]
pub enum PendingInput {
    #[default]
    None = 0,
    Ordinary = 1,
    Extending = 2,
}

/// Execution events relevant to session input admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionInputEvent {
    ChatStarted,
    ToolCalled,
    StepEnded,
    Terminal,
}

/// Unrecognized event code supplied by a host adapter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InvalidSessionInputEvent(pub f64);

impl fmt::Display for InvalidSessionInputEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid session input event: {}", self.0)
    }
}

impl std::error::Error for InvalidSessionInputEvent {}

impl TryFrom<f64> for SessionInputEvent {
    type Error = InvalidSessionInputEvent;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        match value {
            0.0 => Ok(Self::ChatStarted),
            1.0 => Ok(Self::ToolCalled),
            2.0 => Ok(Self::StepEnded),
            3.0 => Ok(Self::Terminal),
            _ => Err(InvalidSessionInputEvent(value)),
        }
    }
}

/// Tracks run boundaries while the host retains payloads, validation and commits.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct SessionInputAdmission {
    in_flight: bool,
    called_tools: bool,
    pending: PendingInput,
}

impl SessionInputAdmission {
    /// Whether an injection should wait for the current model round.
    pub const fn in_flight(&self) -> bool {
        self.in_flight
    }

    /// What the host has successfully queued.
    pub const fn pending(&self) -> PendingInput {
        self.pending
    }

    /// Applies a request boundary explicitly signaled by the execution host.
    pub const fn set_round(&mut self, in_flight: bool) {
        self.in_flight = in_flight;
    }

    /// Advances the round and reports when the host should commit queued inputs.
    pub fn observe(&mut self, event: SessionInputEvent) -> bool {
        match event {
            SessionInputEvent::ChatStarted => {
                self.in_flight = true;
                self.called_tools = false;
                false
            }
            _ if !self.in_flight => false,
            SessionInputEvent::ToolCalled => {
                self.called_tools = true;
                false
            }
            SessionInputEvent::StepEnded if !self.called_tools => false,
            SessionInputEvent::StepEnded | SessionInputEvent::Terminal => {
                self.in_flight = false;
                true
            }
        }
    }

    /// Records the type of input after the host successfully stores its payload.
    pub const fn record_queued(&mut self, extending: bool) {
        if extending {
            self.pending = PendingInput::Extending;
        } else if matches!(self.pending, PendingInput::None) {
            self.pending = PendingInput::Ordinary;
        }
    }

    /// Clears pending input after its successful commit or explicit reset.
    pub const fn clear_queued(&mut self) {
        self.pending = PendingInput::None;
    }

    /// Opens the round for delivery if queued input should extend this run.
    ///
    /// The queue stays eligible until the host confirms the history commit.
    pub const fn claim_extending(&mut self) -> bool {
        if !matches!(self.pending, PendingInput::Extending) {
            return false;
        }
        self.in_flight = false;
        true
    }
}

/// Apply one operation and return the updated snapshot for bindings without finalizers.
pub fn input_admission(input: &Value) -> Result<Value, Fault> {
    let mut state = input
        .get("state")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|error| Fault::new("TypeError", error.to_string()))?
        .unwrap_or_default();
    let updated = apply_admission(&mut state, input)?;
    Ok(json!({"state": state, "value": updated}))
}

fn apply_admission(state: &mut SessionInputAdmission, input: &Value) -> Result<Value, Fault> {
    let argument = input.get("arg");
    let flag = argument.and_then(Value::as_bool).unwrap_or_default();
    match input.get("method").and_then(Value::as_str) {
        Some("inFlight") => return Ok(json!(state.in_flight())),
        Some("pending") => return Ok(json!(state.pending() as u32)),
        Some("setRound") => state.set_round(flag),
        Some("observe") => {
            let event = SessionInputEvent::try_from(argument.and_then(Value::as_f64).unwrap_or(f64::NAN))
                .map_err(|error| Fault::new("TypeError", error.to_string()))?;
            return Ok(json!(state.observe(event)));
        }
        Some("recordQueued") => state.record_queued(flag),
        Some("clearQueued") => state.clear_queued(),
        Some("claimExtending") => return Ok(json!(state.claim_extending())),
        _ => return Err(Fault::new("TypeError", "Unknown session input admission operation")),
    }
    Ok(Value::Null)
}

/// Requested JavaScript facts in the order the session contract reads them.
#[repr(u32)]
#[derive(Clone, Copy)]
pub enum OutstandingInputFact {
    App,
    Interrupted,
    User,
    ManagedNotice,
}

impl OutstandingInputFact {
    #[must_use]
    pub fn address(self, index: u32) -> f64 {
        f64::from(index) * 4.0 + f64::from(self as u32)
    }
}

pub(crate) fn outstanding_message(app: bool, user: bool, producer: Option<&str>) -> Option<bool> {
    if app && producer == Some("turn-interrupted") {
        return Some(false);
    }
    if app && user && !matches!(producer, Some("managed-team" | "managed-team-settlement")) {
        return None;
    }
    Some(user)
}

/// Stop at the most recent decisive message. The fact reader owns the JS
/// message and can propagate its getter's original exception.
pub fn has_outstanding_session_input<E>(
    count: u32,
    mut read: impl FnMut(u32, OutstandingInputFact) -> Result<bool, E>,
) -> Result<bool, E> {
    use OutstandingInputFact::{App, Interrupted, ManagedNotice, User};
    for index in (0..count).rev() {
        if read(index, App)? {
            if read(index, Interrupted)? {
                return Ok(false);
            }
            if read(index, User)? && !read(index, ManagedNotice)? {
                continue;
            }
        }
        return read(index, User);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drains_after_tool_steps_and_terminal_events() {
        let mut admission = SessionInputAdmission::default();
        assert!(!admission.observe(SessionInputEvent::Terminal));
        assert!(!admission.observe(SessionInputEvent::ChatStarted));
        assert!(!admission.observe(SessionInputEvent::StepEnded));
        assert!(admission.in_flight());
        assert!(!admission.observe(SessionInputEvent::ToolCalled));
        assert!(admission.observe(SessionInputEvent::StepEnded));
        assert!(!admission.in_flight());

        assert!(!admission.observe(SessionInputEvent::ChatStarted));
        assert!(!admission.observe(SessionInputEvent::StepEnded));
        assert!(admission.observe(SessionInputEvent::Terminal));
    }

    #[test]
    fn leaves_ordinary_deliveries_for_the_next_run() {
        let mut admission = SessionInputAdmission::default();
        admission.set_round(true);
        admission.record_queued(false);
        assert_eq!(admission.pending(), PendingInput::Ordinary);
        assert!(!admission.claim_extending());
        assert!(admission.in_flight());
        admission.record_queued(true);
        admission.record_queued(false);
        assert!(admission.claim_extending());
        assert!(!admission.in_flight());
        assert_eq!(admission.pending(), PendingInput::Extending);
        admission.clear_queued();
        assert_eq!(admission.pending(), PendingInput::None);
    }
}
