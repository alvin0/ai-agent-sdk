//! Own the current child receipt and terminal refusal of a program tool.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct ChildId(u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    InvalidLimit,
    Unavailable,
    Receipt,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Stop {
    Fatal,
    Authority,
    /// The run ends because its ledger allows no more tool calls.
    Ledger,
    Budget,
    Cap(u16),
    StaleBefore(String),
    StaleDuring(String),
}

impl Stop {
    fn public_fault(&self) -> (&'static str, String) {
        match self {
            Self::Fatal => ("PROGRAM_CLOSED", "an earlier tool call failed fatally".into()),
            Self::Authority => (
                "PROGRAM_CLOSED",
                "retained-result authority could not be checked".into(),
            ),
            Self::Ledger => {
                let (code, message) = super::Closed::Cancelled.refusal();
                (code, message.into())
            }
            Self::Budget => (
                "PROGRAM_BUDGET_EXHAUSTED",
                "the turn has spent its tool-call budget".into(),
            ),
            Self::Cap(maximum) => (
                "PROGRAM_CALL_CAP",
                format!("the program reached its limit of {maximum} tool calls"),
            ),
            Self::StaleBefore(name) => (
                "PROGRAM_STALE_CATALOG",
                format!("\"{name}\" changed after the program started"),
            ),
            Self::StaleDuring(name) => (
                "PROGRAM_STALE_CATALOG",
                format!("\"{name}\" changed while the program was running"),
            ),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Admit {
    Execute(ChildId),
    Refuse { code: &'static str, message: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Idle,
    Received(ChildId),
    Executing(ChildId),
}

pub(super) struct Port<Tool> {
    allowed: BTreeSet<Tool>,
    maximum: u16,
    requests: u16,
    next_dispatch: u32,
    phase: Phase,
    stopped: Option<Stop>,
}

impl<Tool: Ord> Port<Tool> {
    pub(super) fn new(maximum: u16, allowed: impl IntoIterator<Item = Tool>) -> Result<Self, Fault> {
        if !(1..=1000).contains(&maximum) {
            return Err(Fault::InvalidLimit);
        }
        Ok(Self {
            allowed: allowed.into_iter().collect(),
            maximum,
            requests: 0,
            next_dispatch: 1,
            phase: Phase::Idle,
            stopped: None,
        })
    }

    pub(super) fn request(&mut self, tool: &Tool, label: &str) -> Admit {
        if let Some(stop) = &self.stopped {
            return refusal(stop);
        }
        if let Some((code, message)) = super::Closed::call_refusal(None, self.phase != Phase::Idle) {
            let message = message.into();
            return Admit::Refuse { code, message };
        }
        self.requests = self.requests.saturating_add(1);
        if self.requests > self.maximum {
            return self.stop(Stop::Cap(self.maximum));
        }
        if !self.allowed.contains(tool) {
            return Admit::Refuse {
                code: "PROGRAM_TOOL_NOT_ALLOWED",
                message: format!("the program may not call \"{label}\""),
            };
        }
        let id = ChildId(u32::from(self.requests));
        self.phase = Phase::Received(id);
        Admit::Execute(id)
    }

    pub(super) fn dispatch(&mut self, id: ChildId) -> Result<u32, Fault> {
        if self.stopped.is_some() {
            return Err(Fault::Unavailable);
        }
        if self.phase != Phase::Received(id) {
            return Err(Fault::Receipt);
        }
        let sequence = self.next_dispatch;
        self.next_dispatch = self.next_dispatch.checked_add(1).ok_or(Fault::InvalidLimit)?;
        self.phase = Phase::Executing(id);
        Ok(sequence)
    }

    pub(super) fn settled(&mut self, id: ChildId) -> Result<(), Fault> {
        if !matches!(self.phase, Phase::Received(expected) | Phase::Executing(expected) if id == expected) {
            return Err(Fault::Receipt);
        }
        self.phase = Phase::Idle;
        Ok(())
    }

    pub(super) const fn is_stopped(&self) -> bool {
        self.stopped.is_some()
    }

    pub(super) fn stop(&mut self, reason: Stop) -> Admit {
        refusal(self.stopped.get_or_insert(reason))
    }
}

fn refusal(stop: &Stop) -> Admit {
    let (code, message) = stop.public_fault();
    Admit::Refuse { code, message }
}

#[cfg(test)]
mod tests {
    use super::{Admit, ChildId, Fault, Port, Stop};

    #[test]
    fn requests_spend_the_budget_before_authorization_and_receipts_are_unique() -> Result<(), Fault> {
        let mut port = Port::new(2, ["read"])?;
        assert!(matches!(
            port.request(&"write", "write"),
            Admit::Refuse {
                code: "PROGRAM_TOOL_NOT_ALLOWED",
                ..
            }
        ));
        assert_eq!(port.request(&"read", "read"), Admit::Execute(ChildId(2)));
        assert_eq!(port.dispatch(ChildId(1)), Err(Fault::Receipt));
        assert_eq!(port.dispatch(ChildId(2)), Ok(1));
        assert!(matches!(
            port.request(&"read", "read"),
            Admit::Refuse {
                code: "PROGRAM_CALL_IN_FLIGHT",
                ..
            }
        ));
        assert_eq!(port.settled(ChildId(1)), Err(Fault::Receipt));
        port.settled(ChildId(2))?;
        assert!(matches!(
            port.request(&"read", "read"),
            Admit::Refuse {
                code: "PROGRAM_CALL_CAP",
                ..
            }
        ));
        assert!(matches!(
            port.stop(Stop::Fatal),
            Admit::Refuse {
                code: "PROGRAM_CALL_CAP",
                ..
            }
        ));
        assert_eq!(port.settled(ChildId(2)), Err(Fault::Receipt));
        Ok(())
    }
}
