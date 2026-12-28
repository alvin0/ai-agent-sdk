//! Decide which external capability can unblock a managed lead invocation.
use super::MemberId;
use crate::run_engine::Fault;
use serde::{Deserialize, Serialize};

const WAKE_LIMIT: u8 = 3;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct WakeId(u32);

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(super) enum Step {
    WaitForMembers {
        members: Vec<MemberId>,
    },
    WaitForLead,
    Wake {
        id: WakeId,
        add_synthesis_input: bool,
    },
    Finished,
    /// The team was disposed while a caller waited for it.
    Closed,
    Failed {
        message: String,
    },
    Exhausted {
        used: u8,
        limit: u8,
    },
}

pub(super) struct Facts {
    pub(super) automatic: bool,
    pub(super) lead_running: bool,
    pub(super) lead_yielded: bool,
    pub(super) lead_has_input: bool,
    pub(super) pending: Vec<MemberId>,
    pub(super) revision: u64,
}

#[derive(Default)]
pub(super) struct Synthesis {
    next: u32,
    active: Option<WakeId>,
    revision: u64,
    wakes: u8,
    exhausted: bool,
}

impl Synthesis {
    pub(super) fn step(&mut self, facts: Facts) -> Result<Step, Fault> {
        if self.active.is_some() {
            return Err(Fault::CompletionOrder);
        }
        if !facts.pending.is_empty() {
            self.wakes = 0;
            return Ok(Step::WaitForMembers { members: facts.pending });
        }
        if facts.revision != self.revision {
            self.revision = facts.revision;
            self.wakes = 0;
        }
        if facts.lead_running {
            return Ok(Step::WaitForLead);
        }
        if self.exhausted || !facts.automatic || !(facts.lead_yielded || facts.lead_has_input) {
            return Ok(Step::Finished);
        }
        if !facts.lead_has_input && self.wakes >= WAKE_LIMIT {
            self.exhausted = true;
            return Ok(Step::Exhausted {
                used: self.wakes,
                limit: WAKE_LIMIT,
            });
        }
        let id = WakeId(self.next);
        self.next = self.next.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.active = Some(id);
        if !facts.lead_has_input {
            self.wakes = self.wakes.checked_add(1).ok_or(Fault::IdExhausted)?;
        }
        Ok(Step::Wake {
            id,
            add_synthesis_input: !facts.lead_has_input,
        })
    }

    pub(super) fn acknowledge(&mut self, id: WakeId) -> Result<(), Fault> {
        if self.active != Some(id) {
            return Err(Fault::CompletionOrder);
        }
        self.active = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Facts, Fault, MemberId, Step, Synthesis, WakeId};

    fn facts(revision: u64) -> Facts {
        Facts {
            automatic: true,
            lead_running: false,
            lead_yielded: true,
            lead_has_input: false,
            pending: Vec::new(),
            revision,
        }
    }

    #[test]
    fn defers_lead_wakes_while_workers_or_the_lead_are_running() -> Result<(), Fault> {
        let mut state = Synthesis::default();
        assert_eq!(
            state.step(Facts {
                pending: vec![MemberId(1)],
                ..facts(0)
            })?,
            Step::WaitForMembers {
                members: vec![MemberId(1)]
            }
        );
        assert_eq!(
            state.step(Facts {
                lead_running: true,
                ..facts(1)
            })?,
            Step::WaitForLead
        );
        Ok(())
    }

    #[test]
    fn resetting_the_budget_requires_new_worker_evidence_and_rejects_an_old_receipt() -> Result<(), Fault> {
        let mut state = Synthesis::default();
        let report = state.step(Facts {
            lead_has_input: true,
            ..facts(1)
        })?;
        assert_eq!(
            report,
            Step::Wake {
                id: WakeId(0),
                add_synthesis_input: false
            }
        );
        state.acknowledge(WakeId(0))?;
        for sequence in 1..4 {
            assert_eq!(
                state.step(facts(1))?,
                Step::Wake {
                    id: WakeId(sequence),
                    add_synthesis_input: true
                }
            );
            assert!(matches!(
                state.acknowledge(WakeId(sequence + 1)),
                Err(Fault::CompletionOrder)
            ));
            state.acknowledge(WakeId(sequence))?;
        }
        let next = state.step(Facts {
            lead_has_input: true,
            ..facts(2)
        })?;
        assert_eq!(
            next,
            Step::Wake {
                id: WakeId(4),
                add_synthesis_input: false
            }
        );
        state.acknowledge(WakeId(4))?;
        for sequence in 5..8 {
            assert!(matches!(state.step(facts(2))?, Step::Wake { .. }));
            state.acknowledge(WakeId(sequence))?;
        }
        assert_eq!(state.step(facts(2))?, Step::Exhausted { used: 3, limit: 3 });
        assert_eq!(state.step(facts(2))?, Step::Finished);
        Ok(())
    }
}
