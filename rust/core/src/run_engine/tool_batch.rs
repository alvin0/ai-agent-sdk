//! Tool work is prepared and started in model order. Bodies may overlap only in a parallel segment.
use super::{ToolCall, ToolId};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SlotId(u32);

impl SlotId {
    pub(super) const fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HostValueId(u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Exclusive,
    Parallel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Ready,
    Preparing(SlotId),
    Starting(SlotId),
    Settling,
    Finished,
}

#[derive(Debug)]
pub(super) enum Action {
    Prepare {
        slot: SlotId,
        call: ToolCall,
    },
    /// The calls before a held one have settled.
    Resume {
        slot: SlotId,
    },
    Start {
        slot: SlotId,
        args: HostValueId,
    },
    Execute {
        slot: SlotId,
        tool: ToolId,
    },
    Local {
        slot: SlotId,
    },
    Publish {
        slots: Vec<SlotId>,
    },
    Finished,
}

#[derive(Debug)]
pub(super) enum Preparation {
    Allowed {
        args: HostValueId,
        mode: Mode,
    },
    Exclusive {
        tool: ToolId,
    },
    Local,
    /// The body never runs. The call still takes its place in the order of its mode.
    Declined {
        mode: Mode,
    },
}

enum Body {
    Parsed(HostValueId),
    Exclusive(ToolId),
    Local,
}

struct Prepared {
    slot: SlotId,
    body: Body,
    mode: Mode,
}

pub(super) struct ToolBatch {
    queued: VecDeque<(SlotId, ToolCall)>,
    ready: Option<Prepared>,
    held: Option<SlotId>,
    phase: Phase,
    running: Vec<SlotId>,
    parallel_limit: usize,
    exclusive: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    InvalidLimit,
    WrongPhase,
    SlotMismatch,
    TooManyCalls,
}

impl ToolBatch {
    pub(super) fn new(calls: Vec<ToolCall>, parallel_limit: usize) -> Result<Self, Fault> {
        if parallel_limit == 0 {
            return Err(Fault::InvalidLimit);
        }
        let queued = calls
            .into_iter()
            .enumerate()
            .map(|(index, call)| {
                let index = u32::try_from(index).map_err(|_| Fault::TooManyCalls)?;
                Ok((SlotId(index), call))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            queued,
            ready: None,
            held: None,
            phase: Phase::Ready,
            running: Vec::new(),
            parallel_limit,
            exclusive: false,
        })
    }

    /// Preview up to the parallel limit without admitting another slot.
    pub(super) fn sibling(&self, count: usize) -> Option<(SlotId, ToolCall)> {
        if count >= self.parallel_limit {
            return None;
        }
        self.queued.get(count.checked_sub(1)?).cloned()
    }

    pub(super) fn next(&mut self) -> Result<Action, Fault> {
        if self.phase != Phase::Ready {
            return Err(Fault::WrongPhase);
        }
        let drain = self.running.len() >= self.parallel_limit || self.exclusive;
        if drain
            || self
                .ready
                .as_ref()
                .is_some_and(|ready| ready.mode == Mode::Exclusive && !self.running.is_empty())
        {
            return Ok(self.publish());
        }
        if let Some(ready) = self.ready.take() {
            self.exclusive = ready.mode == Mode::Exclusive;
            self.phase = Phase::Starting(ready.slot);
            return Ok(match ready.body {
                Body::Parsed(args) => Action::Start { slot: ready.slot, args },
                Body::Exclusive(tool) => Action::Execute { slot: ready.slot, tool },
                Body::Local => Action::Local { slot: ready.slot },
            });
        }
        if let Some(slot) = self.held.take() {
            self.phase = Phase::Preparing(slot);
            return Ok(Action::Resume { slot });
        }
        if let Some((slot, call)) = self.queued.pop_front() {
            self.phase = Phase::Preparing(slot);
            return Ok(Action::Prepare { slot, call });
        }
        if self.running.is_empty() {
            self.phase = Phase::Finished;
            Ok(Action::Finished)
        } else {
            Ok(self.publish())
        }
    }

    pub(super) fn prepared(&mut self, slot: SlotId, result: Preparation) -> Result<Action, Fault> {
        self.expect_preparing(slot)?;
        self.phase = Phase::Ready;
        match result {
            Preparation::Allowed { args, mode } => {
                self.ready = Some(Prepared {
                    slot,
                    body: Body::Parsed(args),
                    mode,
                });
                self.next()
            }
            Preparation::Exclusive { tool } => {
                self.ready = Some(Prepared {
                    slot,
                    body: Body::Exclusive(tool),
                    mode: Mode::Exclusive,
                });
                self.next()
            }
            Preparation::Local => {
                self.ready = Some(Prepared {
                    slot,
                    body: Body::Local,
                    mode: Mode::Exclusive,
                });
                self.next()
            }
            Preparation::Declined { mode } => {
                self.exclusive |= mode == Mode::Exclusive;
                self.running.push(slot);
                self.next()
            }
        }
    }

    /// Do calls before the one in preparation still run?
    pub(super) fn occupied(&self) -> bool {
        !self.running.is_empty()
    }

    /// An exclusive call waits until the calls before it have settled. It keeps its preparation.
    pub(super) fn hold(&mut self, slot: SlotId) -> Result<Action, Fault> {
        self.expect_preparing(slot)?;
        self.held = Some(slot);
        Ok(self.publish())
    }

    fn expect_preparing(&self, slot: SlotId) -> Result<(), Fault> {
        match self.phase {
            Phase::Preparing(expected) if expected == slot => Ok(()),
            Phase::Preparing(_) => Err(Fault::SlotMismatch),
            _ => Err(Fault::WrongPhase),
        }
    }

    /// Is the very next scheduler action guaranteed to drain the bodies?
    /// Never fold an acknowledgement across a prepare or another launch.
    pub(super) fn drains_on_start(&self) -> bool {
        self.exclusive || self.queued.is_empty() || self.running.len().saturating_add(1) >= self.parallel_limit
    }

    pub(super) fn started(&mut self, slot: SlotId) -> Result<Action, Fault> {
        let Phase::Starting(expected) = self.phase else {
            return Err(Fault::WrongPhase);
        };
        if expected != slot {
            return Err(Fault::SlotMismatch);
        }
        self.phase = Phase::Ready;
        self.running.push(slot);
        self.next()
    }

    /// The first results are published. The calls behind them go on.
    pub(super) fn published(&mut self, slots: &[SlotId]) -> Result<Action, Fault> {
        if self.phase != Phase::Settling {
            return Err(Fault::WrongPhase);
        }
        if !self.running.starts_with(slots) {
            return Err(Fault::SlotMismatch);
        }
        self.running.drain(..slots.len());
        if !self.running.is_empty() {
            return Ok(self.publish());
        }
        self.exclusive = false;
        self.phase = Phase::Ready;
        self.next()
    }

    /// The run ends in front of a call. Returns the calls that still have to settle.
    pub(super) fn close(&mut self) -> Option<Action> {
        self.queued.clear();
        self.ready = None;
        self.held = None;
        (!self.running.is_empty()).then(|| self.publish())
    }

    pub(super) fn unannounced(&mut self) -> impl Iterator<Item = ToolCall> + '_ {
        self.queued.drain(..).map(|(_, call)| call)
    }

    fn publish(&mut self) -> Action {
        self.phase = Phase::Settling;
        Action::Publish {
            slots: self.running.clone(),
        }
    }
}

impl From<SlotId> for HostValueId {
    fn from(slot: SlotId) -> Self {
        Self(slot.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Fault, HostValueId, Mode, Preparation, SlotId, ToolBatch, ToolCall};

    fn call(id: &str) -> ToolCall {
        ToolCall {
            call_id: id.into(),
            tool_name: "lookup".into(),
            raw_arguments: "{}".into(),
        }
    }

    fn start_parallel(batch: &mut ToolBatch) -> Result<(), Fault> {
        assert!(matches!(batch.next()?, Action::Prepare { slot: SlotId(0), .. }));
        assert!(matches!(
            batch.prepared(
                SlotId(0),
                Preparation::Allowed {
                    args: HostValueId(31),
                    mode: Mode::Parallel,
                }
            )?,
            Action::Start {
                slot: SlotId(0),
                args: HostValueId(31)
            }
        ));
        assert!(matches!(
            batch.started(SlotId(0))?,
            Action::Prepare { slot: SlotId(1), .. }
        ));
        Ok(())
    }

    #[test]
    fn a_rust_local_body_waits_for_prior_parallel_work_and_settles_in_order() -> Result<(), Fault> {
        let mut batch = ToolBatch::new(vec![call("parallel"), call("local")], 4)?;
        start_parallel(&mut batch)?;
        assert!(matches!(
            batch.prepared(SlotId(1), Preparation::Local)?,
            Action::Publish { slots } if slots == [SlotId(0)]
        ));
        assert!(matches!(
            batch.published(&[SlotId(0)])?,
            Action::Local { slot: SlotId(1) },
        ));
        assert!(matches!(
            batch.started(SlotId(1))?, Action::Publish { slots } if slots == [SlotId(1)]
        ));
        assert!(matches!(batch.published(&[SlotId(1)])?, Action::Finished));
        Ok(())
    }

    #[test]
    fn exclusive_start_waits_for_prior_parallel_publication() -> Result<(), Fault> {
        let mut batch = ToolBatch::new(vec![call("first"), call("second")], 4)?;
        start_parallel(&mut batch)?;
        assert!(matches!(batch.prepared(SlotId(1), Preparation::Allowed {
            args: HostValueId(32), mode: Mode::Exclusive,
        })?, Action::Publish { slots } if slots == [SlotId(0)]));
        assert!(matches!(
            batch.published(&[SlotId(0)])?,
            Action::Start {
                slot: SlotId(1),
                args: HostValueId(32)
            }
        ));
        assert!(matches!(batch.started(SlotId(1))?, Action::Publish { slots } if slots == [SlotId(1)]));
        assert!(matches!(batch.published(&[SlotId(1)])?, Action::Finished));
        Ok(())
    }
}
