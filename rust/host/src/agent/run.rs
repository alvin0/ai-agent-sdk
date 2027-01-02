//! Pull-based execution. All in-flight futures belong to the invocation.
use super::{Resources, agent, cancellation::Signals, work::Work};
use crate::{
    Cancel, Error, Event, Response,
    core::run_engine::agent::{Packet, RunInput},
};
use crate::{core::observation::RunStatus, runtime::Permit};
use std::collections::VecDeque;
mod accounting;
mod handle;
mod host;
pub use handle::RunHandle;
mod interrupt;
mod observer;
mod skills;
mod sources;
pub use host::ProgramHost;

/// One conversation. Move it between tasks or await one invocation at a time.
pub struct Session {
    pub(super) state: agent::Session,
    pub(super) resources: Resources,
}

mod start;

/// One lazy invocation. Delivery is paced by calls to next or finish.
pub struct Run<'s> {
    caller: Option<Box<agent::CallerOperations>>,
    settlement: Option<Box<agent::Settlement>>,
    state: &'s mut agent::Session,
    host: &'s Resources,
    input: Option<crate::UserInput>,
    streaming: bool,
    active: bool,
    inbox: Option<std::sync::Arc<handle::Inbox>>,
    signals: Signals,
    events: VecDeque<Event>,
    result: Option<Result<Response, Error>>,
    delivered: bool,
    work: Work,
    program: Option<Box<super::program::Driver>>,
    permit: Option<Permit>,
    skills: Option<Box<skills::Driver>>,
}

impl<'s> Run<'s> {
    pub(super) fn new(session: &'s mut Session, input: crate::UserInput, streaming: bool) -> Self {
        Self::bind(&mut session.state, &session.resources, Some(input), streaming)
    }

    fn bind(
        state: &'s mut agent::Session,
        host: &'s Resources,
        input: Option<crate::UserInput>,
        streaming: bool,
    ) -> Self {
        let mut work = Work::default();
        let program = super::program::Driver::open(host, &mut work);
        Self {
            caller: host
                .accounting
                .as_ref()
                .map(|port| Box::new(host.requests.caller_operations(port.clone()))),
            settlement: None,
            program,
            state,
            host,
            input,
            streaming,
            active: false,
            inbox: None,
            signals: Signals::default(),
            events: VecDeque::new(),
            result: None,
            delivered: false,
            work,
            permit: None,
            skills: None,
        }
    }

    pub(super) fn cancellation_reason(&self) -> Option<&str> {
        self.signals.reason()
    }

    pub(super) fn deliver(
        &mut self,
        deliver: impl FnOnce(&mut agent::Session, &Resources) -> Result<(), Error>,
    ) -> Result<(), Error> {
        deliver(self.state, self.host)
    }

    /// Send a message between events. Returns the entry count including queued input.
    /// Text defaults to user provenance. An active request keeps its original prompt.
    pub fn inject(&mut self, input: impl Into<crate::UserMessage>) -> Result<u32, Error> {
        self.state.inject_with(input.into(), || self.host.identity::<16>())
    }

    /// Attach a cancellation signal before polling the invocation.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.signals.parent = Some(cancel);
        self
    }

    /// Add instructions for this run alone. By default only the session instructions apply.
    pub fn with_additional_instructions(mut self, text: impl Into<String>) -> Result<Self, Error> {
        if self.input.is_none() {
            return Err(Error::config(
                "cannot change additional instructions after a run has started",
            ));
        }
        let base = self.work.template.as_ref().unwrap_or(&self.host.requests);
        self.work.template = Some(base.with_additional_instructions(text)?);
        Ok(self)
    }

    /// Override the agent format for this invocation. Every new run inherits the definition again.
    pub fn with_output_format(mut self, format: crate::OutputFormat) -> Result<Self, Error> {
        if self.input.is_none() {
            return Err(Error::config("cannot change outputFormat after a run has started"));
        }
        let base = self.work.template.as_ref().unwrap_or(&self.host.requests);
        self.work.template = Some(base.with_output_format(format)?);
        Ok(self)
    }

    /// Select a model for this invocation only. Defaults to the model bound by the agent.
    pub fn with_model(mut self, provider: impl Into<String>, model: impl Into<String>) -> Result<Self, Error> {
        if self.input.is_none() {
            return Err(Error::config("cannot change model after a run has started"));
        }
        self.work.select(self.host, provider.into(), model.into())?;
        Ok(self)
    }

    /// Use the runtime default for one provider, leaving the session's model unchanged.
    /// Without a default, specify both fields with [Self::with_model].
    pub fn with_provider(self, provider: &str) -> Result<Self, Error> {
        let Some(runtime) = self.host.providers.runtime.as_ref() else {
            return Err(Error::config("a provider-only override requires a runtime"));
        };
        let target = runtime.default_model(provider)?;
        self.with_model(target.provider, target.id)
    }

    /// Select the image fallback before reading events. Defaults to projection.
    pub fn with_image_policy(mut self, policy: crate::InputPolicy) -> Result<Self, Error> {
        if self.input.is_none() {
            return Err(Error::config("cannot change imagePolicy after a run has started"));
        }
        let base = self.work.template.as_ref().unwrap_or(&self.host.requests);
        self.work.template = Some(base.with_image_policy(policy));
        Ok(self)
    }

    /// Select the document fallback before reading events. Defaults to projection.
    pub fn with_document_policy(mut self, policy: crate::InputPolicy) -> Result<Self, Error> {
        if self.input.is_none() {
            return Err(Error::config("cannot change documentPolicy after a run has started"));
        }
        let base = self.work.template.as_ref().unwrap_or(&self.host.requests);
        self.work.template = Some(base.with_document_policy(policy));
        Ok(self)
    }

    /// Check a structured answer after parsing it as T. Unset by default.
    /// The validator runs only for valid final JSON that decodes as T. False rejects the answer.
    pub fn with_output_validator<T: agent::DeserializeOwned>(
        mut self,
        validate: impl Fn(&T) -> bool + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        if self.input.is_none() {
            return Err(Error::config("cannot change validateOutput after a run has started"));
        }
        self.work.validator = Some(agent::OutputCheck::validate(validate));
        Ok(self)
    }

    /// Advertise a JSON Schema and retain the typed result alongside the original text.
    /// The parser result must round-trip through JSON. No parser is installed by default.
    /// Configure before reading the first event.
    pub fn with_structured_output<
        I: agent::DeserializeOwned + 'static,
        T: agent::Serialize + agent::DeserializeOwned + PartialEq + Send + Sync + 'static,
    >(
        self,
        name: impl Into<String>,
        schema: crate::RuntimeSchema<I, T>,
    ) -> Result<Self, Error> {
        let (format, check) = agent::OutputCheck::structured(name.into(), schema);
        let mut run = self.with_output_format(format)?;
        run.work.validator = Some(check);
        Ok(run)
    }

    /// Set a positive output ceiling before polling. By default every step inherits the agent's ceiling.
    /// This affects only this run. Summaries keep their own output limits.
    pub fn with_max_tokens(mut self, tokens: u32) -> Result<Self, Error> {
        if self.input.is_none() {
            return Err(Error::config("cannot change maxTokens after a run has started"));
        }
        let base = self.work.template.as_ref().unwrap_or(&self.host.requests);
        self.work.template = Some(base.with_max_tokens(tokens)?);
        Ok(self)
    }

    /// Return one public event. An error is delivered once and retained for finish.
    /// This operation is cancel-safe in tokio::select!. A later call resumes pending work.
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
            match self.drive().await {
                Ok(packet) => self.accept(packet),
                Err(error) => {
                    self.interrupt_account(&error);
                    let reason = error.to_string();
                    self.signals.local.cancel(reason.clone());
                    self.work.stop_model(&reason).await;
                    self.interrupt(reason, true);
                    self.result = Some(Err(error));
                }
            }
            if !self.active {
                self.settle();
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

    fn accept(&mut self, mut packet: Packet) {
        if let Some(scope) = self.caller.as_mut() {
            scope.publish(&packet);
        }
        if let Some(permit) = &mut self.permit {
            permit.dispatch(&packet);
        }
        if let Some(port) = self.work.tools.programs.as_mut() {
            port.capture(self.state.program_start(&mut packet));
        }
        self.work.accept(&mut packet);
        self.events = packet.events.into();
        self.result = packet.end.map(|end| end.result);
        self.active = self.result.is_none();
        if self.active && self.skills.is_some() {
            self.prepare_skills();
        }
    }

    fn prepare_input(&mut self, input: crate::UserInput) -> Result<RunInput, Error> {
        let host = self.host;
        self.state.require_open()?;
        self.permit = host.owner.as_ref().map(|owner| owner.acquire()).transpose()?;
        let mut input = RunInput {
            input,
            run_id: host.identity::<16>()?,
            trace_id: host.identity::<16>()?,
            span_id: host.identity::<8>()?,
            turn_trace_id: host.identity::<16>()?,
            started: host.clock.now(),
            stream: self.streaming,
        };
        if let Some(scope) = self.caller.as_ref() {
            scope.prepare(&mut input);
        }
        if host.handlers.approve.is_some() || host.handlers.lifecycle_enabled() {
            self.work.tools.requests.run_id = Some(input.run_id.clone());
        }
        if let Some(program) = self.program.as_mut() {
            program.run_id.clone_from(&self.work.tools.requests.run_id);
        }
        if self.state.has_skills() {
            self.skills = Some(skills::Driver::new(input.run_id.clone()));
        }
        self.signals.start(host.requests.timeout())?;
        if let Some(permit) = &mut self.permit {
            self.signals.local = permit.signal();
            permit.start_run(&input);
        }
        Ok(input)
    }

    async fn advance(&mut self) -> Result<Packet, Error> {
        if let Some(input) = self.input.take() {
            let input = self.prepare_input(input)?;
            let host = self.host;
            let template = self.work.template.as_ref().unwrap_or(&host.requests);
            host.handlers.initial_hooks(self.state)?;
            return self.state.start_accounted(
                input,
                self.signals.reason(),
                (template, self.work.validator.is_some(), host.accounting.as_deref()),
            );
        }
        let host = self.host;
        self.signals.check()?;
        if self.settlement.is_some() {
            return self.settle_call().await;
        }
        if self.skills.is_some()
            && let Some(packet) = self.wait_for_skills().await?
        {
            return Ok(packet);
        }
        if let Some(id) = self.work.maintenance() {
            let (events, receipts) = self.work.prepare_summary(id, self.state.maintenance(), host)?;
            return self.after_summary(events, receipts);
        }
        if let Some(summary) = &mut self.work.summary {
            summary.perform(host, &self.signals, None).await?;
            let (events, receipts) = self.work.finish_summary(self.state.maintenance(), host.clock.now())?;
            return self.after_summary(events, receipts);
        }
        let receipts = tokio::select! {
            biased;
            error = self.signals.interrupted() => return Err(error),
            batch = self.work.perform(host, &self.signals) => batch?,
            events=super::program::drive(&mut self.program,self.state,host,&self.signals),
                if self.program.is_some()=>return self.after_summary(events?,None),
        };
        if let Some(permit) = &mut self.permit {
            permit.complete(&receipts);
        }
        let receipts = if let Some(port) = host.accounting.as_ref() {
            match self
                .state
                .accounting_step(receipts, port.as_ref(), &mut self.work.estimation.request)?
            {
                agent::AccountingStep::Forward(receipts) => receipts,
                agent::AccountingStep::Record(pending) => {
                    self.settlement = Some(pending);
                    return self.settle_call().await;
                }
            }
        } else {
            receipts
        };
        if self.skills.is_some() {
            return self.complete_step(receipts).await;
        }
        self.finish_receipts(receipts)
    }

    fn after_summary(&mut self, events: Vec<Event>, receipts: Option<agent::Receipts>) -> Result<Packet, Error> {
        let Some(receipts) = receipts else {
            return Ok(Packet {
                hook: None,
                events,
                effects: Vec::new(),
                end: None,
                model_wait_ms: None,
                estimate_usage: None,
            });
        };
        let mut packet = self.state.resume(receipts)?;
        packet.events.splice(..0, events);
        Ok(packet)
    }

    fn settle(&mut self) {
        self.inbox = None;
        let Some(permit) = self.permit.take() else { return };
        let status = run_status(self.result.as_ref());
        permit.finish_run(self.state.last_report(), status, self.host.clock.as_ref());
    }
}

pub(super) fn run_status(result: Option<&Result<Response, Error>>) -> RunStatus {
    match result {
        Some(Ok(_)) => RunStatus::Success,
        Some(Err(Error::Cancelled { .. })) | None => RunStatus::Aborted,
        Some(Err(_)) => RunStatus::Error,
    }
}
