//! Advance ready tool-body continuations without coupling the progress of sibling slots.
use super::{
    Fault, SlotId, ToolOutcome, ToolResult,
    authorization::PolicyId,
    continuation::{Chain, ContinuationId, Effect as Next, InvocationId, Stage},
    protocol::supplied::Supplied,
    thrown::Thrown,
    tool_batch::HostValueId,
    tool_deadline::ToolDeadline,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Value {
    Returned { result: Supplied },
    Threw(Thrown),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reply {
    slot: SlotId,
    receipt: Receipt,
}

impl Reply {
    /// Read the result that a hook of a nested call returned.
    pub(super) fn nested(mut self) -> Self {
        if let Receipt::Callback {
            value: Value::Returned { result },
            ..
        } = &mut self.receipt
        {
            *result = result.clone().nested();
        }
        self
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Receipt {
    PipelineExpired {
        failure: Option<Thrown>,
    },
    Next {
        invocation: InvocationId,
        request: ContinuationId,
    },
    Callback {
        invocation: InvocationId,
        value: Value,
    },
    Body {
        invocation: InvocationId,
        outcome: BodyOutcome,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum BodyOutcome {
    TimedOut,
    Returned { result: Box<ToolOutcome> },
    Threw(Thrown),
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    Invoke {
        slot: SlotId,
        args: HostValueId,
        invocation: InvocationId,
        policy: PolicyId,
    },
    Execute {
        slot: SlotId,
        args: HostValueId,
        invocation: InvocationId,
    },
    Resolve {
        slot: SlotId,
        request: ContinuationId,
        value: Value,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Start {
    pub(super) action: Action,
    pub(super) fresh: bool,
}

#[derive(Debug)]
pub(super) enum Root {
    Value(Value),
    PipelineTimedOut,
}

#[derive(Debug)]
struct Slot {
    args: HostValueId,
    chain: Chain,
    bodies: BTreeSet<InvocationId>,
    deadline: Option<ToolDeadline>,
    result: Option<Root>,
    pipeline: bool,
    expired: bool,
    root_finished: bool,
}

impl Value {
    const fn returned(result: Box<ToolResult>) -> Self {
        Self::Returned {
            result: Supplied::Valid(result),
        }
    }
}

#[derive(Debug)]
pub(super) struct Wave {
    order: Vec<SlotId>,
    slots: BTreeMap<SlotId, Slot>,
    active: usize,
    legacy_errors: bool,
}

impl Wave {
    pub(super) fn new(legacy_errors: bool) -> Self {
        Self {
            order: Vec::new(),
            slots: BTreeMap::new(),
            active: 0,
            legacy_errors,
        }
    }

    pub(super) fn admit(
        &mut self,
        (slot, args, deadline): (SlotId, HostValueId, Option<ToolDeadline>),
        (policies, pipeline): (Vec<PolicyId>, bool),
    ) -> Result<Action, Fault> {
        if self.slots.contains_key(&slot) {
            return Err(Fault::CompletionOrder);
        }
        let mut row = Slot {
            args,
            deadline,
            chain: Chain::new(Stage::Around, policies),
            bodies: BTreeSet::new(),
            result: None,
            pipeline,
            expired: false,
            root_finished: false,
        };
        let next = row.chain.start().map_err(continuation_fault)?;
        let action = row.advance(slot, next)?.ok_or(Fault::CompletionKind)?;
        self.order.push(slot);
        self.slots.insert(slot, row);
        self.active = self.active.checked_add(1).ok_or(Fault::CompletionCount)?;
        Ok(action)
    }

    #[cfg(test)]
    fn start(
        slots: impl IntoIterator<Item = (SlotId, HostValueId)>,
        policies: &[PolicyId],
        legacy_errors: bool,
    ) -> Result<(Self, Vec<Action>), Fault> {
        let mut wave = Self::new(legacy_errors);
        let actions = slots
            .into_iter()
            .map(|(slot, args)| wave.admit((slot, args, None), (policies.to_vec(), false)))
            .collect::<Result<_, _>>()?;
        Ok((wave, actions))
    }

    pub(super) fn resume(&mut self, receipts: Vec<Reply>) -> Result<Vec<Action>, Fault> {
        if receipts.is_empty() {
            return Err(Fault::CompletionCount);
        }
        let mut actions = Vec::new();
        for Reply { slot, receipt } in receipts {
            let row = self.slots.get_mut(&slot).ok_or(Fault::CompletionOrder)?;
            if row.expired {
                continue;
            }
            let action = match receipt {
                Receipt::PipelineExpired { failure } => {
                    row.expire(failure)?;
                    None
                }
                receipt => {
                    let next = row.receive(receipt, self.legacy_errors)?;
                    row.advance(slot, next)?
                }
            };
            if let Some(action) = action {
                actions.push(action);
            } else {
                self.active = self.active.checked_sub(1).ok_or(Fault::CompletionCount)?;
            }
        }
        Ok(actions)
    }

    pub(super) fn finished(&self) -> bool {
        self.active == 0
    }

    pub(super) fn pending_continuations(&self) -> bool {
        self.slots.values().any(|slot| slot.chain.has_pending())
    }

    pub(super) fn take_roots(&mut self) -> Result<Vec<(SlotId, Root)>, Fault> {
        if !self.finished() {
            return Err(Fault::CompletionCount);
        }
        self.order
            .iter()
            .copied()
            .map(|slot| {
                self.slots
                    .get_mut(&slot)
                    .and_then(|row| row.result.take())
                    .map(|outcome| (slot, outcome))
                    .ok_or(Fault::CompletionOrder)
            })
            .collect()
    }
}

impl Slot {
    fn expire(&mut self, failure: Option<Thrown>) -> Result<(), Fault> {
        if !self.pipeline || self.root_finished {
            return Err(Fault::CompletionOrder);
        }
        self.expired = true;
        self.root_finished = true;
        self.bodies.clear();
        self.chain.abandon();
        self.result = Some(failure.map_or(Root::PipelineTimedOut, |thrown| Root::Value(Value::Threw(thrown))));
        Ok(())
    }

    fn receive(&mut self, receipt: Receipt, legacy_errors: bool) -> Result<Next<Value>, Fault> {
        match receipt {
            Receipt::PipelineExpired { .. } => Err(Fault::CompletionKind),
            Receipt::Next { invocation, request } => self.chain.enter(invocation, request).map_err(continuation_fault),
            Receipt::Callback { invocation, value } => {
                if self.bodies.contains(&invocation) {
                    return Err(Fault::CompletionKind);
                }
                let value = match value {
                    Value::Returned { result } => Value::returned(result.accept()?),
                    Value::Threw(thrown) => Value::Threw(thrown),
                };
                self.chain.complete(invocation, value).map_err(continuation_fault)
            }
            Receipt::Body { invocation, outcome } => {
                if !self.bodies.remove(&invocation) {
                    return Err(Fault::CompletionOrder);
                }
                let value = match outcome {
                    BodyOutcome::Returned { mut result } => match result.unshared.take() {
                        Some(thrown) => Value::Threw(*thrown),
                        None => Value::returned(Box::new(result.project(legacy_errors)?)),
                    },
                    BodyOutcome::Threw(thrown) => Value::Threw(thrown),
                    BodyOutcome::TimedOut => Value::returned(Box::new(
                        self.deadline
                            .ok_or(Fault::CompletionKind)?
                            .result()
                            .project(legacy_errors)?,
                    )),
                };
                self.chain.complete(invocation, value).map_err(continuation_fault)
            }
        }
    }

    fn advance(&mut self, slot: SlotId, next: Next<Value>) -> Result<Option<Action>, Fault> {
        Ok(Some(match next {
            Next::Invoke {
                invocation,
                interceptor,
                stage: Stage::Around,
            } => Action::Invoke {
                slot,
                args: self.args,
                invocation,
                policy: interceptor,
            },
            Next::Terminal {
                invocation,
                stage: Stage::Around,
            } => {
                if !self.bodies.insert(invocation) {
                    return Err(Fault::CompletionOrder);
                }
                Action::Execute {
                    slot,
                    args: self.args,
                    invocation,
                }
            }
            Next::Resolve { request, result } => Action::Resolve {
                slot,
                request,
                value: result,
            },
            Next::Complete { result } => {
                self.root_finished = true;
                self.result = Some(Root::Value(result));
                return Ok(None);
            }
            Next::Invoke { .. } | Next::Terminal { .. } => return Err(Fault::CompletionKind),
        }))
    }
}

fn continuation_fault(error: super::continuation::Fault) -> Fault {
    use super::continuation::Fault as ChainFault;
    match error {
        ChainFault::IdExhausted => Fault::IdExhausted,
        ChainFault::AlreadyStarted | ChainFault::InvalidContinuation => Fault::CompletionKind,
        ChainFault::UnknownInvocation | ChainFault::DuplicateRequest => Fault::CompletionOrder,
    }
}

#[cfg(test)]
mod tests;
