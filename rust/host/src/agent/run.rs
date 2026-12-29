//! Pull-based execution. All in-flight futures belong to the invocation.
use super::{Resources, agent, tools::Group};
use crate::{
    Cancel, Error, Event, ModelStream, Response,
    core::run_engine::{
        Completion, Effect, EffectId,
        agent::{CallTiming, Packet, Receipts, RunInput},
    },
};
use std::collections::VecDeque;

/// One conversation. Move it between tasks or await one invocation at a time.
pub struct Session {
    pub(super) state: agent::Session,
    pub(super) resources: Resources,
}

impl Session {
    /// Run to completion. Dropping the future interrupts active work.
    pub async fn run(&mut self, input: impl Into<String>) -> Result<Response, Error> {
        Run::new(self, input.into(), false).finish().await
    }

    /// Start a lazy event reader. Dropping it interrupts the run.
    pub fn stream(&mut self, input: impl Into<String>) -> Run<'_> {
        Run::new(self, input.into(), true)
    }
}

/// One lazy invocation. Delivery is paced by calls to next or finish.
pub struct Run<'s> {
    session: &'s mut Session,
    input: Option<String>,
    streaming: bool,
    active: bool,
    cancel: Cancel,
    effects: Vec<Effect>,
    events: VecDeque<Event>,
    result: Option<Result<Response, Error>>,
    delivered: bool,
    work: Work,
}

#[derive(Default)]
struct Work {
    model: Option<ModelStream>,
    timing: Option<CallTiming>,
    tools: Group,
}

impl<'s> Run<'s> {
    fn new(session: &'s mut Session, input: String, streaming: bool) -> Self {
        Self {
            session,
            input: Some(input),
            streaming,
            active: false,
            cancel: Cancel::new(),
            effects: Vec::new(),
            events: VecDeque::new(),
            result: None,
            delivered: false,
            work: Work::default(),
        }
    }

    /// Attach a cancellation signal before polling the invocation.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.cancel = cancel;
        self
    }

    /// Return one public event. An error is delivered once and retained for finish.
    pub async fn next(&mut self) -> Option<Result<Event, Error>> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Some(Ok(event));
            }
            if self.delivered {
                return None;
            }
            if let Some(result) = &self.result {
                self.delivered = true;
                return result.as_ref().err().cloned().map(Err);
            }
            match self.advance().await {
                Ok(packet) => {
                    self.effects = packet.effects;
                    self.events = packet.events.into();
                    self.result = packet.end.map(|end| end.result);
                    self.active = self.result.is_none();
                }
                Err(error) => {
                    self.interrupt(error.to_string());
                    self.result = Some(Err(error));
                }
            }
        }
    }

    /// Drain remaining work and take the result.
    pub async fn finish(mut self) -> Result<Response, Error> {
        while self.next().await.is_some() {}
        self.result
            .take()
            .ok_or_else(|| Error::host("missing terminal packet"))?
    }

    async fn advance(&mut self) -> Result<Packet, Error> {
        let host = &self.session.resources;
        if let Some(text) = self.input.take() {
            let input = RunInput {
                text,
                run_id: host.identity::<16>()?,
                trace_id: host.identity::<16>()?,
                span_id: host.identity::<8>()?,
                started: host.clock.now(),
                stream: self.streaming,
            };
            return self.session.state.start(input);
        }
        let effects = std::mem::take(&mut self.effects);
        let receipts = tokio::select! {
            biased;
            reason = self.cancel.cancelled() => return Err(Error::Cancelled { reason: reason.into() }),
            batch = self.work.perform(effects, host, self.cancel.clone()) => batch?,
        };
        self.session.state.resume(receipts)
    }

    fn interrupt(&mut self, reason: String) {
        if !std::mem::take(&mut self.active) {
            return;
        }
        self.cancel.cancel(reason.clone());
        let now = self.session.resources.clock.now();
        if let Ok(packet) = self.session.state.interrupt(now, reason, self.work.timing.take()) {
            self.events.extend(packet.events);
        }
        self.work = Work::default();
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        if self.active {
            self.interrupt("run dropped".into());
        }
    }
}

impl Work {
    async fn perform(&mut self, effects: Vec<Effect>, host: &Resources, cancel: Cancel) -> Result<Receipts, Error> {
        if effects.is_empty() {
            return Err(Error::host("engine requested no work before completion"));
        }
        let mut replies = Vec::with_capacity(effects.len());
        for effect in effects {
            replies.push(self.effect(effect, host, cancel.clone()).await?);
        }
        let model = if self.model.is_none() { self.timing.take() } else { None };
        Ok(Receipts {
            replies,
            model,
            at: host.clock.now(),
        })
    }

    async fn effect(&mut self, effect: Effect, host: &Resources, cancel: Cancel) -> Result<Completion, Error> {
        match effect {
            Effect::Model { id, stage, messages } => {
                let request = host.requests.request(stage, messages, cancel);
                self.timing = Some(CallTiming {
                    id: host.identity::<16>()?,
                    span_id: host.identity::<8>()?,
                    started: host.clock.now(),
                    first_output_ms: None,
                });
                self.model = Some(host.model.stream(request));
                self.read(id, host).await
            }
            Effect::Pull { id } => self.read(id, host).await,
            Effect::CloseModel { id, .. } => {
                self.model = None;
                Ok(Completion::closed(id))
            }
            effect => self.tools.perform(host, effect, cancel).await,
        }
    }

    async fn read(&mut self, id: EffectId, host: &Resources) -> Result<Completion, Error> {
        let model = self.model.as_mut().ok_or_else(|| Error::host("missing model stream"))?;
        let next = model.next().await;
        if next.as_ref().is_none_or(Result::is_err) {
            self.model = None;
        } else if let (Some(timing), Some(Ok(chunk))) = (&mut self.timing, &next) {
            timing.observe(chunk, host.clock.as_ref());
        }
        Completion::model_read(id, next)
    }
}
