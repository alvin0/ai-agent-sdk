//! A suspended interceptor chain. The host owns callback promises and executes
//! only the layer that Rust selects when a callback calls its continuation.
use super::authorization::PolicyId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(transparent)]
pub struct InvocationId(u32);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(transparent)]
pub struct ContinuationId(u32);

impl ContinuationId {
    // A linear typed interceptor forwards at most once and returns the inner answer unchanged.
    pub(super) fn forward(parent: InvocationId) -> Self {
        Self(parent.0)
    }
    pub(super) fn forwarded(self) -> InvocationId {
        InvocationId(self.0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Stage {
    Before,
    After,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(super) enum Effect<T> {
    Invoke {
        invocation: InvocationId,
        interceptor: PolicyId,
        stage: Stage,
        /// The `next` that waits for this callback.
        request: Option<ContinuationId>,
    },
    Terminal {
        invocation: InvocationId,
        stage: Stage,
    },
    Resolve {
        request: ContinuationId,
        result: T,
    },
    Complete {
        result: T,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    AlreadyStarted,
    UnknownInvocation,
    InvalidContinuation,
    DuplicateRequest,
    IdExhausted,
}

#[derive(Debug)]
struct Invocation {
    position: usize,
    continuation: Option<ContinuationId>,
    has_next: bool,
}

#[derive(Debug)]
pub(super) struct Chain {
    stage: Stage,
    order: Vec<PolicyId>,
    pending: BTreeMap<InvocationId, Invocation>,
    continuations: BTreeMap<ContinuationId, InvocationId>,
    next_id: u32,
    started: bool,
}

impl Chain {
    pub(super) fn new(stage: Stage, order: Vec<PolicyId>) -> Self {
        Self {
            stage,
            order,
            pending: BTreeMap::new(),
            continuations: BTreeMap::new(),
            next_id: 0,
            started: false,
        }
    }

    pub(super) fn start<T>(&mut self) -> Result<Effect<T>, Fault> {
        if self.started {
            return Err(Fault::AlreadyStarted);
        }
        let first = self.issue(0, None)?;
        self.started = true;
        Ok(first)
    }

    pub(super) fn enter<T>(&mut self, parent: InvocationId, request: ContinuationId) -> Result<Effect<T>, Fault> {
        let parent = self.pending.get(&parent).ok_or(Fault::UnknownInvocation)?;
        if !parent.has_next {
            return Err(Fault::InvalidContinuation);
        }
        if self.continuations.contains_key(&request) {
            return Err(Fault::DuplicateRequest);
        }
        let position = parent.position.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.issue(position, Some(request))
    }

    pub(super) fn is_outermost(&self, id: InvocationId) -> bool {
        self.pending
            .get(&id)
            .is_some_and(|invocation| invocation.continuation.is_none())
    }

    pub(super) fn complete<T>(&mut self, id: InvocationId, result: T) -> Result<Effect<T>, Fault> {
        let invocation = self.pending.remove(&id).ok_or(Fault::UnknownInvocation)?;
        if let Some(request) = invocation.continuation {
            self.continuations.remove(&request);
            Ok(Effect::Resolve { request, result })
        } else {
            Ok(Effect::Complete { result })
        }
    }

    fn issue<T>(&mut self, position: usize, continuation: Option<ContinuationId>) -> Result<Effect<T>, Fault> {
        let invocation = InvocationId(self.next_id);
        self.next_id = self.next_id.checked_add(1).ok_or(Fault::IdExhausted)?;
        let interceptor = self.order.get(position).copied();
        self.pending.insert(
            invocation,
            Invocation {
                position,
                continuation,
                has_next: interceptor.is_some(),
            },
        );
        if let Some(request) = continuation {
            self.continuations.insert(request, invocation);
        }
        Ok(match interceptor {
            Some(interceptor) => Effect::Invoke {
                invocation,
                interceptor,
                stage: self.stage,
                request: continuation,
            },
            None => Effect::Terminal {
                invocation,
                stage: self.stage,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Chain, ContinuationId, Effect, Fault, InvocationId, Stage};
    use crate::run_engine::authorization::PolicyId;

    #[test]
    fn resumes_independent_calls_to_the_same_continuation() -> Result<(), Fault> {
        let mut chain = Chain::new(Stage::Before, vec![PolicyId(13), PolicyId(19)]);
        assert!(matches!(
            chain.start::<u32>()?,
            Effect::Invoke {
                invocation: InvocationId(0),
                ..
            }
        ));
        assert!(matches!(
            chain.enter::<u32>(InvocationId(0), ContinuationId(24))?,
            Effect::Invoke {
                invocation: InvocationId(1),
                interceptor: PolicyId(19),
                ..
            },
        ));
        assert!(matches!(
            chain.enter::<u32>(InvocationId(0), ContinuationId(24)),
            Err(Fault::DuplicateRequest)
        ));
        assert!(matches!(
            chain.enter::<u32>(InvocationId(0), ContinuationId(29))?,
            Effect::Invoke {
                invocation: InvocationId(2),
                ..
            }
        ));
        assert!(matches!(
            chain.complete(InvocationId(2), 11)?,
            Effect::Resolve {
                request: ContinuationId(29),
                result: 11
            }
        ));
        assert!(matches!(
            chain.complete(InvocationId(1), 10)?,
            Effect::Resolve {
                request: ContinuationId(24),
                result: 10
            }
        ));
        assert!(matches!(
            chain.complete(InvocationId(0), 1)?,
            Effect::Complete { result: 1 }
        ));
        Ok(())
    }
}
