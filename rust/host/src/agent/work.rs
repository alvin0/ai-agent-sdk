//! Store the current batch, started work and partial receipts across polls of the reader.
use super::{Resources, cancellation::Signals, retry, tools::Group};
use crate::{
    Cancel, Error, PreparedTool,
    core::run_engine::{
        Completion, Effect, EffectId, Messages, ModelStage, SlotId,
        agent::{CallTiming, ModelCleanup, ModelPoll, Packet, Receipts},
    },
};
use std::{collections::VecDeque, time::Duration};
use tokio::time::Instant;

type Validator = Box<dyn Fn(&str) -> bool + Send + Sync>;
#[derive(Default)]
pub(super) struct Work {
    pub(super) estimation: super::estimation::Estimation,
    pub(super) validator: Option<Validator>,
    pub(super) summary: Option<super::compact::Summary>,
    pub(super) selected: Option<std::sync::Arc<dyn crate::Model>>,
    pub(super) template: Option<super::RequestTemplate>,
    pub(super) effects: VecDeque<Effect>,
    replies: Vec<Completion>,
    waiting: Option<Pending>,
    timer: Option<(EffectId, SlotId, Instant)>,
    model: Option<crate::core::run_engine::agent::ModelDispatch>,
    cleanup: Option<(Instant, ModelCleanup)>,
    checkpoint: Option<Box<(EffectId, crate::ModelRequest)>>,
    timing: Option<CallTiming>,
    pub(super) tools: Group,
    wait_ms: Option<f64>,
    performed: bool,
}

pub(super) enum Pending {
    AfterBatch(super::callbacks::AfterBatch),
    Intercept(super::callbacks::Review),
    Permission(super::callbacks::PermissionWork),
    Broker(EffectId, super::callbacks::Task<Result<crate::ApprovalAnswer, Error>>),
    Post(Box<super::callbacks::AfterTool>),
    Callback(std::pin::Pin<Box<dyn Future<Output = Completion> + Send>>),
    Close(EffectId),
    Read(EffectId, f64, Option<Instant>),
    Execute(EffectId, (PreparedTool, Option<crate::ToolCompletion>)),
    Started(EffectId),
    Settle(EffectId, Vec<SlotId>),
}

impl Work {
    pub(super) fn accept(&mut self, packet: &mut Packet) {
        self.performed = false;
        self.wait_ms = packet.model_wait_ms;
        self.estimation.due = packet.estimate_usage.take();
        self.tools.requests.hook = packet.hook.take();
        self.effects = std::mem::take(&mut packet.effects).into();
    }

    pub(super) fn maintenance(&self) -> Option<EffectId> {
        match self.effects.front()? {
            Effect::Maintain { id, .. } => Some(*id),
            _ => None,
        }
    }

    pub(super) fn close_stream(&mut self, reason: &str) {
        if let Some(model) = self.model.take()
            && let Some(cleanup) = model.stop(reason)
        {
            self.cleanup = Some((Instant::now(), cleanup));
        }
    }

    pub(super) async fn stop_model(&mut self, reason: &str) {
        self.close_stream(reason);
        if let Some((start, cleanup)) = self.cleanup.as_mut() {
            let expired = cleanup
                .expired(tokio::time::sleep_until(*start + cleanup.timeout()))
                .await;
            if let Some(timing) = self.timing.as_mut() {
                timing.cleanup = Some(cleanup.outcome(expired));
            }
            self.cleanup = None;
        }
    }

    pub(super) fn stopped(&mut self) -> (Option<CallTiming>, bool) {
        (self.timing.take(), self.performed)
    }

    pub(super) async fn perform(&mut self, host: &Resources, signals: &Signals) -> Result<Receipts, Error> {
        self.perform_for(host, signals, &signals.local).await
    }

    pub(super) async fn perform_for(
        &mut self,
        host: &Resources,
        signals: &Signals,
        cancel: &Cancel,
    ) -> Result<Receipts, Error> {
        if self.estimation.active() {
            return self.estimation.perform(host).await;
        }
        loop {
            signals.check()?;
            if self.waiting.is_some() {
                let receipt = self.await_receipt(host).await?;
                self.timer = None;
                self.replies.push(receipt);
                self.waiting = None;
                continue;
            }
            let Some(effect) = self.effects.pop_front() else {
                return self.receipts(host);
            };
            self.performed = true;
            self.timer = self.tools.watch(&effect);
            if let Some((id, slot, deadline)) = self.timer
                && deadline <= Instant::now()
            {
                self.replies.push(self.tools.expired(id, slot, true));
                self.timer = None;
                continue;
            }
            self.dispatch(effect, host, cancel.clone())?;
        }
    }

    async fn await_receipt(&mut self, host: &Resources) -> Result<Completion, Error> {
        let Some((id, slot, deadline)) = self.timer else {
            return self.complete(host).await;
        };
        tokio::select! {
            biased;
            _=tokio::time::sleep_until(deadline)=>Ok(self.tools.expired(id, slot, false)),
            receipt=self.complete(host)=>receipt,
        }
    }

    async fn complete(&mut self, host: &Resources) -> Result<Completion, Error> {
        Ok(
            match self
                .waiting
                .as_mut()
                .ok_or_else(|| Error::host("no pending operation"))?
            {
                Pending::Close(id) => {
                    let (start, cleanup) = self
                        .cleanup
                        .as_mut()
                        .ok_or_else(|| Error::host("missing model cleanup"))?;
                    let expired = cleanup
                        .expired(tokio::time::sleep_until(*start + cleanup.timeout()))
                        .await;
                    let receipt = cleanup.receipt(*id, expired);
                    self.cleanup = None;
                    receipt
                }
                Pending::Read(id, opened, deadline) => {
                    let read = (*id, *opened, *deadline);
                    self.read(read, host).await?
                }
                Pending::Broker(id, reply) => Completion::broker_reply(*id, reply.as_mut().await)?,
                Pending::Callback(reply) => reply.as_mut().await,
                Pending::Post(review) => {
                    review
                        .finish(
                            &host.handlers,
                            (host.requests.conversation_id(), self.tools.requests.run_id.as_deref()),
                            self.tools.requests.inbox.as_ref(),
                        )
                        .await?
                }
                Pending::AfterBatch(batch) => batch.finish(&host.handlers, self.tools.requests.inbox.as_ref()).await?,
                Pending::Permission(work) => self.tools.permission(host, work).await,
                Pending::Intercept(review) => self.tools.review(host, review).await,
                Pending::Execute(id, (tool, meta)) => {
                    let mut reply = Completion::executed(*id, tool.body.as_mut().await);
                    if let Some(meta) = meta {
                        meta.completed(&mut reply);
                    }
                    reply
                }
                Pending::Started(id) => self.tools.started(*id).await,
                Pending::Settle(id, slots) => self.tools.settle(*id, slots).await?,
            },
        )
    }

    fn receipts(&mut self, host: &Resources) -> Result<Receipts, Error> {
        if self.replies.is_empty() {
            return Err(Error::host("engine requested no work before completion"));
        }
        let model = if self.model.is_none() { self.timing.take() } else { None };
        Ok(Receipts {
            estimate: None,
            replies: std::mem::take(&mut self.replies),
            model,
            at: host.clock.now(),
        })
    }

    fn validate_output(&mut self, id: EffectId, text: &str) -> Result<(), Error> {
        let validate = self
            .validator
            .as_ref()
            .ok_or_else(|| Error::host("missing output validator"))?;
        self.replies.push(Completion::OutputValidated {
            id,
            valid: validate(text),
        });
        Ok(())
    }

    fn provider<'a>(&'a self, host: &'a Resources) -> Result<&'a dyn crate::Model, Error> {
        self.selected
            .as_deref()
            .or(host.model.as_deref())
            .ok_or_else(|| Error::host("model dispatch outside a model run"))
    }

    fn request(
        &self,
        host: &Resources,
        (stage, messages): (ModelStage, Messages),
        cancel: Cancel,
    ) -> Result<crate::ModelRequest, Error> {
        let template = self.template.as_ref().unwrap_or(&host.requests);
        let mut request = template.request(stage, messages, cancel);
        let adapter = self.provider(host)?;
        template.project(&mut request, adapter)?;
        request.project_replay(|name| {
            host.providers
                .resolve(name)
                .is_some_and(|m| std::ptr::addr_eq(m.as_ref(), adapter))
                || name == template.provider()
        });
        Ok(request)
    }

    fn model(&mut self, id: EffectId, mut request: crate::ModelRequest, host: &Resources) -> Result<(), Error> {
        host.configure_account(&mut request);
        self.timing = Some(host.timing(&mut request)?);
        self.start_read(id, host)?;
        self.estimation.capture(host, &request);
        if let Some(record) = host.handlers.provider_retry.clone() {
            request = request.on_provider_retry(move |event| record(event));
        }
        let provider = self
            .selected
            .as_ref()
            .or(host.model.as_ref())
            .cloned()
            .ok_or_else(|| Error::host("model dispatch outside a model run"))?;
        self.model = Some(crate::core::run_engine::agent::ModelDispatch::new(provider, request));
        Ok(())
    }

    fn take_checkpoint(&mut self, request: EffectId) -> Result<crate::ModelRequest, Error> {
        self.checkpoint
            .take()
            .filter(|pair| pair.0 == request)
            .map(|pair| pair.1)
            .ok_or_else(|| Error::host("missing model checkpoint"))
    }

    fn dispatch(&mut self, effect: Effect, host: &Resources, cancel: Cancel) -> Result<(), Error> {
        match effect {
            Effect::TerminalRecovery { id, context } => self.replies.push(host.handlers.recover(id, &context)),
            Effect::RenderToolError { id, failure } => {
                let text = host.handlers.renderer.render(&failure);
                self.replies.push(Completion::ToolErrorRendered { id, text });
            }
            effect @ Effect::SpillToolOutput { .. } => {
                self.waiting = Some(host.save_spill(effect)?);
            }
            effect @ Effect::MemoryStore { .. } => {
                self.waiting = Some(super::store::dispatch(host, effect.store_call()?, cancel)?);
            }
            Effect::FinalPrompt { id, proposed } => {
                let template = self.template.as_ref().unwrap_or(&host.requests);
                self.replies
                    .push(template.final_prompt(id, proposed, || host.identity::<16>())?);
            }
            Effect::FinalConfirmed { id } => {
                let template = self.template.as_ref().unwrap_or(&host.requests);
                self.replies.push(template.final_confirmed(id)?);
            }
            Effect::ValidateOutput { id, text } => self.validate_output(id, &text)?,
            Effect::ResolveContext { id, request } => {
                let template = self.template.as_ref().unwrap_or(&host.requests);
                self.waiting = Some(
                    host.handlers
                        .sections
                        .dispatch(template.context_call(id, request, cancel))?,
                );
            }
            Effect::Pull { id } => self.start_read(id, host)?,
            failure @ Effect::RequestError { .. } => {
                let frame = self.tools.requests.take_frame();
                self.waiting = Some(retry::review(host, failure, frame)?);
            }
            Effect::CloseModel { id, abort_message, .. } => {
                self.close_stream(&abort_message);
                if self.cleanup.is_some() {
                    self.waiting = Some(Pending::Close(id));
                } else {
                    self.replies.push(Completion::closed(id));
                }
            }
            other => self.dispatch_model(other, host, cancel)?,
        }
        Ok(())
    }

    fn dispatch_model(&mut self, effect: Effect, host: &Resources, cancel: Cancel) -> Result<(), Error> {
        match effect {
            Effect::ResolveModelInput { id } => {
                let template = self.template.as_ref().unwrap_or(&host.requests);
                self.replies.push(template.resolve_input(id, self.provider(host)?));
            }
            Effect::Model { id, stage, messages } => {
                let request = self.request(host, (stage, messages), cancel)?;
                self.model(id, request, host)?;
            }
            Effect::CheckpointModel { id, stage, messages } => {
                let request = self.request(host, (stage, messages), cancel)?;
                let frame = self.tools.requests.take_frame();
                self.waiting = Some(Pending::Callback(host.handlers.persist(id, &request, frame)));
                self.checkpoint = Some(Box::new((id, request)));
            }
            Effect::CheckpointTool { id, call, .. } => {
                let frame = self.tools.requests.take_frame();
                self.waiting = Some(Pending::Callback(host.handlers.persist_call(id, call, frame)));
            }
            Effect::DispatchModel { id, request, .. } => {
                let saved = self.take_checkpoint(request)?;
                self.model(id, saved, host)?;
            }
            effect => self.waiting = self.tools.dispatch(host, effect, (cancel, &mut self.replies))?,
        }
        Ok(())
    }

    fn start_read(&mut self, id: EffectId, host: &Resources) -> Result<(), Error> {
        let deadline = self
            .wait_ms
            .map(|ms| {
                Duration::try_from_secs_f64(ms / 1000.0)
                    .map(|delay| Instant::now() + delay)
                    .map_err(|_| Error::host("invalid model wait"))
            })
            .transpose()?;
        self.waiting = Some(Pending::Read(id, host.clock.now().elapsed_ms, deadline));
        Ok(())
    }

    async fn read(
        &mut self,
        (id, opened, deadline): (EffectId, f64, Option<Instant>),
        host: &Resources,
    ) -> Result<Completion, Error> {
        let model = self.model.as_mut().ok_or_else(|| Error::host("missing model stream"))?;
        let timing = self
            .timing
            .as_mut()
            .ok_or_else(|| Error::host("missing model timing"))?;
        let poll = match deadline {
            Some(at) if at <= Instant::now() => ModelPoll::Timer,
            Some(at) => match tokio::time::timeout_at(at, model.next()).await {
                Ok(item) => ModelPoll::Item(item),
                Err(_) => ModelPoll::Timer,
            },
            None => ModelPoll::Item(model.next().await),
        };
        let now = host.clock.now().elapsed_ms;
        match &poll {
            ModelPoll::Item(Some(Ok(chunk))) => timing.observe(chunk, now),
            ModelPoll::Item(_) => self.model = None,
            ModelPoll::Timer => (),
        }
        let elapsed = (opened, now);
        match poll {
            ModelPoll::Item(item) if deadline.is_none() => Completion::model_read(id, item),
            other => Completion::timed_read(id, other, timing.started.elapsed_ms, elapsed),
        }
    }
}

impl Resources {
    pub(super) fn timing(&self, request: &mut crate::ModelRequest) -> Result<CallTiming, Error> {
        Ok(CallTiming {
            cleanup: None,
            attempts: request.track_attempts(self.clock.clone()),
            id: self.identity::<16>()?,
            span_id: self.identity::<8>()?,
            started: self.clock.now(),
            first_output_ms: None,
        })
    }
}
