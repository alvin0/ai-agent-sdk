//! The outstanding future stays with Work when an event reader suspends a poll.
mod checkpoint;
use super::{Resources, SessionBuilder, work::Pending};
use crate::core::run_engine::{
    Completion, SlotId,
    agent::{Callback, Callbacks},
};
use crate::{Approval, ApprovalAnswer, BatchItem, BeforeStep, Error, StepAction, ToolDecision, ToolReview};
use std::{collections::BTreeMap, future::Future, pin::Pin};

type Task<T> = Pin<Box<dyn Future<Output = T> + Send>>;
type Handler<I, O> = Box<dyn Fn(I) -> Task<O> + Send + Sync>;

#[derive(Default)]
pub(super) struct Handlers {
    optimizer: Option<crate::ContextOptimizer>,
    checkpoint: Option<Handler<crate::ModelRequest, Result<(), Error>>>,
    pub(super) sections: super::context::Sections,
    step: Option<Handler<BeforeStep, StepAction>>,
    batch: Option<Handler<Vec<BatchItem>, ()>>,
    review: Option<Handler<ToolReview, ToolDecision>>,
    approve: Option<Handler<Approval, ApprovalAnswer>>,
}

impl Handlers {
    pub(super) fn profile(&self) -> Callbacks {
        Callbacks {
            projection: self.projection(),
            before_model_request: self.checkpoint.is_some(),
            before_step: self.step.is_some(),
            after_tool_batch: self.batch.is_some(),
            before_tool: self.review.is_some(),
            approve: self.approve.is_some(),
        }
    }
}

impl SessionBuilder {
    /// Decide how to proceed before a model step.
    pub fn before_step<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(BeforeStep) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = StepAction> + Send + 'static,
    {
        self.handlers.step = Some(Box::new(move |step| Box::pin(hook(step))));
        self
    }

    /// Observe the calls in each completed batch in model order.
    pub fn after_tool_batch<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(Vec<BatchItem>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.handlers.batch = Some(Box::new(move |batch| Box::pin(hook(batch))));
        self
    }

    /// Review validated arguments before a tool starts.
    pub fn before_tool<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(ToolReview) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolDecision> + Send + 'static,
    {
        self.handlers.review = Some(Box::new(move |tool| Box::pin(hook(tool))));
        self
    }

    /// Answer requests made by the tool interceptor.
    pub fn approve<F, Fut>(mut self, broker: F) -> Self
    where
        F: Fn(Approval) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ApprovalAnswer> + Send + 'static,
    {
        self.handlers.approve = Some(Box::new(move |request| Box::pin(broker(request))));
        self
    }
}

fn call<I, O>(handler: &Option<Handler<I, O>>, input: I) -> Result<Task<O>, Error> {
    let f = handler
        .as_ref()
        .ok_or_else(|| Error::host("missing session callback"))?;
    Ok(f(input))
}

#[derive(Default)]
pub(super) struct Requests {
    pub(super) calls: BTreeMap<SlotId, ToolReview>,
    brokers: BTreeMap<SlotId, Task<ApprovalAnswer>>,
}

pub(super) struct Review {
    pub(super) slot: SlotId,
    pub(super) request: crate::core::run_engine::agent::Interception,
    pub(super) reply: Task<ToolDecision>,
}

impl Requests {
    fn review(&self, slot: SlotId) -> Result<ToolReview, Error> {
        self.calls
            .get(&slot)
            .cloned()
            .ok_or_else(|| Error::host("unknown tool review"))
    }

    pub(super) fn dispatch(
        &mut self,
        host: &Resources,
        callback: Callback,
        cancel: crate::Cancel,
    ) -> Result<Option<Pending>, Error> {
        let handlers = &host.handlers;
        let work: Task<Completion> = match callback {
            Callback::Step(id, step, projection) => handlers.before(id, step, (projection, cancel))?,
            Callback::Batch(id, batch) => {
                let reply = call(&handlers.batch, batch)?;
                Box::pin(async move {
                    reply.await;
                    Completion::HookComplete { id, hook: None }
                })
            }
            Callback::Review(slot, request) => {
                let reply = call(&handlers.review, self.review(slot)?)?;
                return Ok(Some(Pending::Intercept(Review { slot, request, reply })));
            }
            Callback::Approve(id, slot, reason) => {
                let approval = Approval {
                    id: host.identity::<16>()?,
                    call: self.review(slot)?,
                    reason,
                };
                let request = Completion::requested(id, &approval);
                self.brokers.insert(slot, call(&handlers.approve, approval)?);
                Box::pin(async move { request })
            }
            Callback::Await(id, slot) => {
                let reply = self
                    .brokers
                    .remove(&slot)
                    .ok_or_else(|| Error::host("unknown approval"))?;
                Box::pin(async move { Completion::approved(id, reply.await) })
            }
        };
        Ok(Some(Pending::Callback(work)))
    }
}
