//! Store the current batch, started work and partial receipts across polls of the reader.
use super::{Resources, cancellation::Signals, retry, tools::Group};
use crate::{
    Cancel, Error, ModelStream, PreparedTool,
    core::run_engine::{
        Completion, Effect, EffectId, Messages, ModelStage, SlotId,
        agent::{CallTiming, ModelPoll, Receipts},
    },
};
use std::{collections::VecDeque, time::Duration};
use tokio::time::Instant;

type Validator = Box<dyn Fn(&str) -> bool + Send + Sync>;
#[derive(Default)]
pub(super) struct Work {
    pub(super) estimation: super::estimation::Estimation,
    pub(super) validator: Option<Validator>,
    pub(super) summary: Option<Box<super::compact::Summary>>,
    pub(super) selected: Option<std::sync::Arc<dyn crate::Model>>,
    pub(super) template: Option<super::RequestTemplate>,
    effects: VecDeque<Effect>,
    replies: Vec<Completion>,
    waiting: Option<Pending>,
    model: Option<ModelStream>,
    checkpoint: Option<Box<(EffectId, crate::ModelRequest)>>,
    timing: Option<CallTiming>,
    pub(super) tools: Group,
    wait_ms: Option<f64>,
    performed: bool,
}

pub(super) enum Pending {
    Intercept(super::callbacks::Review),
    Permission(super::callbacks::PermissionWork),
    Broker(EffectId, super::callbacks::Task<Result<crate::ApprovalAnswer, Error>>),
    Post(Box<super::callbacks::AfterTool>),
    Callback(std::pin::Pin<Box<dyn Future<Output = Completion> + Send>>),
    Read(EffectId, f64, Option<Instant>),
    Execute(EffectId, PreparedTool),
    Review(EffectId, retry::Review),
    Started(EffectId),
    Settle(EffectId, Vec<SlotId>),
}

impl Work {
    pub(super) fn accept(&mut self, effects: Vec<Effect>, wait_ms: Option<f64>) {
        self.performed = false;
        self.wait_ms = wait_ms;
        self.effects = effects.into();
    }

    pub(super) fn maintenance(&self) -> Option<EffectId> {
        match self.effects.front()? {
            Effect::Maintain { id, .. } => Some(*id),
            _ => None,
        }
    }

    pub(super) fn stopped(&mut self) -> (Option<CallTiming>, bool) {
        (self.timing.take(), self.performed)
    }

    pub(super) async fn perform(&mut self, host: &Resources, signals: &Signals) -> Result<Receipts, Error> {
        if self.estimation.active() {
            return self.estimation.perform(host).await;
        }
        loop {
            signals.check()?;
            if self.waiting.is_some() {
                let receipt = self.complete(host).await?;
                self.replies.push(receipt);
                self.waiting = None;
            } else if let Some(effect) = self.effects.pop_front() {
                self.performed = true;
                self.dispatch(effect, host, signals.local.clone())?;
            } else {
                return self.receipts(host);
            }
        }
    }

    async fn complete(&mut self, host: &Resources) -> Result<Completion, Error> {
        Ok(
            match self
                .waiting
                .as_mut()
                .ok_or_else(|| Error::host("no pending operation"))?
            {
                Pending::Read(id, opened, deadline) => {
                    let read = (*id, *opened, *deadline);
                    self.read(read, host).await?
                }
                Pending::Broker(id, reply) => Completion::broker_reply(*id, reply.as_mut().await)?,
                Pending::Callback(reply) => reply.as_mut().await,
                Pending::Post(review) => review.finish(&host.handlers).await?,
                Pending::Permission(work) => self.tools.permission(host, work).await,
                Pending::Intercept(review) => self.tools.review(host, review).await,
                Pending::Execute(id, tool) => Completion::executed(*id, tool.body.as_mut().await),
                Pending::Review(id, review) => Completion::RetryDecision {
                    id: *id,
                    decision: review.as_mut().await,
                    failure: None,
                    events: Vec::new(),
                },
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

    fn request(
        &self,
        host: &Resources,
        (stage, messages): (ModelStage, Messages),
        cancel: Cancel,
    ) -> Result<crate::ModelRequest, Error> {
        let template = self.template.as_ref().unwrap_or(&host.requests);
        let mut request = template.request(stage, messages, cancel);
        template.project(&mut request, self.selected.as_deref().unwrap_or(host.model.as_ref()))?;
        Ok(request)
    }

    fn model(&mut self, id: EffectId, mut request: crate::ModelRequest, host: &Resources) -> Result<(), Error> {
        self.timing = Some(host.timing(&mut request)?);
        self.start_read(id, host)?;
        self.estimation.capture(host, &request);
        self.model = Some(self.selected.as_ref().unwrap_or(&host.model).stream(request));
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
            Effect::ResolveModelInput { id } => {
                let template = self.template.as_ref().unwrap_or(&host.requests);
                self.replies
                    .push(template.resolve_input(id, self.selected.as_deref().unwrap_or(host.model.as_ref())));
            }
            Effect::Model { id, stage, messages } => {
                let request = self.request(host, (stage, messages), cancel)?;
                self.model(id, request, host)?;
            }
            Effect::CheckpointModel { id, stage, messages } => {
                let request = self.request(host, (stage, messages), cancel)?;
                self.waiting = Some(Pending::Callback(host.handlers.persist(id, &request)));
                self.checkpoint = Some(Box::new((id, request)));
            }
            Effect::DispatchModel { id, request, .. } => {
                let saved = self.take_checkpoint(request)?;
                self.model(id, saved, host)?;
            }
            effect @ Effect::SpillToolOutput { .. } => {
                self.waiting = Some(host.save_spill(effect)?);
            }
            effect @ Effect::MemoryStore { .. } => {
                self.waiting = Some(super::store::dispatch(&host.store, effect.store_call()?)?);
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
            Effect::RequestError {
                id,
                step,
                turn,
                failure,
                consecutive_failures,
                retries,
            } => {
                let request = retry::RequestError {
                    step,
                    turn,
                    failure: failure.into(),
                    consecutive_failures,
                    retries,
                    cancel,
                };
                self.review(host, id, request)?;
            }
            Effect::CloseModel { id, .. } => {
                self.model = None;
                self.replies.push(Completion::closed(id));
            }
            effect => self.waiting = self.tools.dispatch(host, effect, (cancel, &mut self.replies))?,
        }
        Ok(())
    }

    fn review(&mut self, host: &Resources, id: EffectId, request: retry::RequestError) -> Result<(), Error> {
        let handler = host
            .on_error
            .as_ref()
            .ok_or_else(|| Error::host("missing request error handler"))?;
        self.waiting = Some(Pending::Review(id, handler(request)));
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
            attempts: request.track_attempts(self.clock.clone()),
            id: self.identity::<16>()?,
            span_id: self.identity::<8>()?,
            started: self.clock.now(),
            first_output_ms: None,
        })
    }
}
