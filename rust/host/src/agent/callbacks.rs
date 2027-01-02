//! The outstanding future stays with Work when an event reader suspends a poll.
mod checkpoint;
mod wave;
pub use checkpoint::{CheckpointContext, CheckpointRequest};
pub(super) use wave::AfterBatch;
pub(super) mod deadline;
use crate::core::run_engine::agent::HookFrame;
pub mod inbox;
mod interceptors;
mod next;
mod permission;
pub(super) use permission::PermissionWork;
mod questions;
use crate::core::run_engine::agent::{ArgumentAccess, InvocationId};
pub(super) use interceptors::AfterTool;
pub use interceptors::ToolInterceptor;
pub use next::NextDecision;
use next::{Layer, Paused};
mod turn;
use super::{Resources, SessionBuilder, work::Pending};
use crate::core::run_engine::{
    Completion, SlotId,
    agent::{Callback, Callbacks},
};
use crate::{Approval, ApprovalAnswer, BatchItem, BeforeStep, Error, StepAction, ToolDecision, ToolReview};
use crate::{TurnEndContext, TurnEndDecision};
use std::{collections::BTreeMap, future::Future, pin::Pin};

pub(super) type Task<T> = Pin<Box<dyn Future<Output = T> + Send>>;
type Handler<I, O> = Box<dyn Fn(I) -> Task<O> + Send + Sync>;
type RetryObserver = std::sync::Arc<dyn Fn(crate::runtime::ProviderRetryScheduledInput<'_>) + Send + Sync>;
type FallibleHandler<I, O> = Handler<I, Result<O, Error>>;

#[derive(Default)]
pub(super) struct Handlers {
    pub(super) provider_retry: Option<RetryObserver>,
    pub(super) renderer: crate::ToolErrorRendering,
    pub(super) logger: Option<crate::core::run_engine::agent::ToolLogger>,
    pub(super) hook_message_events: bool,
    pub(super) ask: Option<questions::Ask>,
    input_timeout: Option<std::time::Duration>,
    interceptors: Vec<ToolInterceptor>,
    pub(super) lifecycle: super::lifecycle::Lifecycle,
    optimizer: Option<crate::ContextOptimizer>,
    checkpoint: Option<FallibleHandler<CheckpointContext, ()>>,
    hook_timeout: Option<std::time::Duration>,
    hook_teardown: Option<std::time::Duration>,
    checkpoint_tools: bool,
    recovery: Option<turn::Formatter>,
    pub(super) sections: super::context::Sections,
    step: Option<FallibleHandler<BeforeStep, StepAction>>,
    before_completion: Option<FallibleHandler<TurnEndContext, TurnEndDecision>>,
    on_turn_end: Option<FallibleHandler<TurnEndContext, TurnEndDecision>>,
    batch: Option<FallibleHandler<(Vec<BatchItem>, crate::Cancel), ()>>,
    review: Option<Handler<ToolReview, ToolDecision>>,
    pub(super) approve: Option<FallibleHandler<Approval, ApprovalAnswer>>,
}

impl Handlers {
    pub(super) fn profile(&self) -> Callbacks {
        Callbacks {
            tool_rendering: self.renderer.mode(),
            hook_message_events: self.hook_message_events,
            checkpoint_tools: self.checkpoint_tools,
            terminal_recovery: self.recovery.is_some(),
            hook_timeout: self.hook_timeout,
            hook_teardown: self.hook_teardown,
            user_input: self.ask.is_some(),
            user_input_timeout: self.input_timeout,
            projection: self.projection(),
            before_model_request: self.checkpoint.is_some(),
            before_step: self.step.is_some(),
            before_completion: self.before_completion.is_some(),
            on_turn_end: self.on_turn_end.is_some(),
            after_tool_batch: self.batch.is_some(),
            before_tool: self.review.is_some(),
            interceptors: self.interceptors.iter().map(ToolInterceptor::profile).collect(),
            approve: self.approve.is_some(),
        }
    }
}

impl SessionBuilder {
    /// Decide how to proceed before a model step.
    pub fn before_step<F, Fut>(self, hook: F) -> Self
    where
        F: Fn(BeforeStep) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = StepAction> + Send + 'static,
    {
        self.try_before_step(move |input| {
            let reply = hook(input);
            async move { Ok(reply.await) }
        })
    }

    /// Edit, reject or fail before a request. Proceeds by default.
    pub fn try_before_step<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(BeforeStep) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<StepAction, Error>> + Send + 'static,
    {
        self.handlers.step = Some(Box::new(move |step| Box::pin(hook(step))));
        self
    }

    /// Observe the calls in each completed batch in model order.
    pub fn after_tool_batch<F, Fut>(self, hook: F) -> Self
    where
        F: Fn(Vec<BatchItem>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.try_after_tool_batch(move |calls, _| {
            let reply = hook(calls);
            async move {
                reply.await;
                Ok(())
            }
        })
    }

    /// Observe a completed batch or fail the run. No callback by default.
    pub fn try_after_tool_batch<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(Vec<BatchItem>, crate::Cancel) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.handlers.batch = Some(Box::new(move |(calls, cancel)| Box::pin(hook(calls, cancel))));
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
        self.handlers.approve = Some(Box::new(move |request| {
            let reply = broker(request);
            Box::pin(async move { Ok(reply.await) })
        }));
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
    pub(super) inbox: Option<super::lifecycle::Inbox>,
    pub(super) durations: BTreeMap<SlotId, std::time::Duration>,
    pub(super) hook: Option<Box<HookFrame>>,
    questions: BTreeMap<SlotId, questions::Prompt>,
    suspended: BTreeMap<(SlotId, InvocationId), (Paused<ToolDecision>, ArgumentAccess)>,
    pub(super) calls: BTreeMap<SlotId, (ToolReview, String)>,
    brokers: BTreeMap<SlotId, Task<Result<ApprovalAnswer, Error>>>,
    pub(super) run_id: Option<String>,
}

pub(super) struct Review {
    pub(super) slot: SlotId,
    pub(super) request: crate::core::run_engine::agent::Interception,
    reply: Layer<ToolDecision>,
}

impl Requests {
    pub(super) fn retire(&mut self, slot: SlotId) {
        self.calls.remove(&slot);
        self.brokers.remove(&slot);
        self.suspended.retain(|(owner, _), _| *owner != slot);
    }

    pub(super) fn take_frame(&mut self) -> HookFrame {
        *self.hook.take().unwrap_or_default()
    }

    pub(super) async fn advance(&mut self, review: &mut Review) -> ToolDecision {
        match review.reply.advance().await {
            Ok(answer) => answer,
            Err(paused) => {
                self.suspended
                    .insert((review.slot, review.request.key()), (paused, review.request.arguments));
                ToolDecision::Continue
            }
        }
    }
    fn review(&self, slot: SlotId) -> Result<ToolReview, Error> {
        self.calls
            .get(&slot)
            .map(|(review, _)| review.clone())
            .ok_or_else(|| Error::host("unknown tool review"))
    }

    fn resume(
        &mut self,
        slot: SlotId,
        mut request: crate::core::run_engine::agent::Interception,
        inner: ToolDecision,
    ) -> Pending {
        let reply = match self.suspended.remove(&(slot, request.key())) {
            Some((outer, access)) => {
                request.arguments = access;
                outer.resume(inner)
            }
            None => Layer::plain(Box::pin(std::future::ready(inner))),
        };
        Pending::Intercept(Review { slot, request, reply })
    }

    fn request_approval(
        &mut self,
        host: &Resources,
        (id, slot): (crate::core::run_engine::EffectId, SlotId),
        reason: Option<String>,
    ) -> Result<Task<Completion>, Error> {
        let approval = Approval {
            run_id: self.run_id.clone(),
            conversation_id: host.requests.conversation_id().map(str::to_owned),
            id: host.identity::<16>()?,
            call: self.review(slot)?,
            reason,
        };
        let request = Completion::requested(id, &approval);
        let scope = host
            .accounting
            .as_ref()
            .map(|port| super::agent::ApprovalOperation::prepare(port.clone(), &approval));
        let reply = call(&host.handlers.approve, approval)?;
        let scope = scope.map(|open| open());
        self.brokers.insert(
            slot,
            Box::pin(async move {
                let result = reply.await;
                if let Some(scope) = scope {
                    scope.finish(&result);
                }
                result
            }),
        );
        Ok(Box::pin(async move { request }))
    }

    pub(super) fn dispatch(&mut self, host: &Resources, callback: Callback) -> Result<Option<Pending>, Error> {
        let handlers = &host.handlers;
        let work: Task<Completion> = match callback {
            Callback::Ask(id, slot, request, timeout) => self.ask(handlers, (id, slot), (request.into(), timeout))?,
            Callback::Answer(id, slot) => self.answer(id, slot)?,
            Callback::Lifecycle(batch) => self.fire(host, batch)?,
            Callback::ToolHooks(slot, wave) => self.fire_tool(host, slot, *wave)?,
            Callback::ParseHook(..) => return Err(Error::host("missed replacement validation")),
            Callback::Step(id, step, projection) => handlers.before(id, step, (projection, self.take_frame()))?,
            Callback::Turn(id, hook, candidate) => handlers.turn(id, hook, (*candidate, self.take_frame()))?,
            Callback::Batch(id, calls, wave) => {
                return self.after_batch(host, id, (calls, wave)).map(Some);
            }
            Callback::Permission(slot, review) => return self.permission(handlers, slot, review).map(Some),
            Callback::Denied(slot, notice) => self.denied(handlers, slot, notice)?,
            Callback::Resume(slot, request, inner) => {
                return Ok(Some(self.resume(slot, request, inner)));
            }
            Callback::Forward(receipt) => Box::pin(async move { *receipt }),
            Callback::After(slot, mut review) => {
                let (call, _) = self
                    .calls
                    .remove(&slot)
                    .ok_or_else(|| Error::host("missing reviewed tool"))?;
                review.elapsed(self.durations.remove(&slot));
                let task = AfterTool::new(call, review);
                return Ok(Some(Pending::Post(Box::new(task))));
            }
            Callback::Review(slot, mut request) => {
                let reply = handlers.pre_tool(&mut request, self.review(slot)?)?;
                return Ok(Some(Pending::Intercept(Review { slot, request, reply })));
            }
            Callback::Approve(id, slot, reason) => self.request_approval(host, (id, slot), reason)?,
            Callback::Await(id, slot) => {
                let reply = self
                    .brokers
                    .remove(&slot)
                    .ok_or_else(|| Error::host("unknown approval"))?;
                return Ok(Some(Pending::Broker(id, reply)));
            }
        };
        Ok(Some(Pending::Callback(work)))
    }
}

impl super::SessionBuilder {
    /// Set tool failure rendering for sessions and direct runs. Defaults to the code and safe message.
    pub fn tool_error_rendering(mut self, rendering: crate::ToolErrorRendering) -> Self {
        self.handlers.renderer = rendering;
        self
    }
}
