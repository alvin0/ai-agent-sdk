//! Typed command construction and terminal history projection shared by agents and teams.
use super::super::{Input, TraceDetails, commands::CutOff};
use super::{AbortStep, Arc, CallTiming, Error, Message, Moment, Packet, Stamp, Start};

impl super::Session {
    /// True when injected or committed input still needs an answer.
    pub fn has_unanswered_input(&self) -> bool {
        self.state.has_unanswered_input()
    }

    /// Ask the host for a fresh identity only for a message without one.
    pub fn inject_with(
        &mut self,
        input: super::UserMessage,
        identity: impl FnOnce() -> Result<String, Error>,
    ) -> Result<u32, Error> {
        self.require_open()?;
        let id = if input.needs_identity() {
            identity()?
        } else {
            String::new()
        };
        self.inject(input, &id)
    }

    /// Admit a user message with the supplied fallback identity. Queue it if a request is in flight.
    /// The returned entry count includes queued messages. The next request sees them in arrival order.
    pub fn inject(&mut self, input: super::UserMessage, id: &str) -> Result<u32, super::Error> {
        self.require_open()?;
        let prompt = super::super::input::prompt_id(id);
        let input = Input::Message(Box::new(input.into_message(prompt)));
        let message = input
            .into_message(id, self.state.log.next_entry())
            .map_err(super::super::WireFault::Run)?;
        Ok(self.state.inject_message(message)?)
    }
}

/// Input to a fresh run. Identity and timestamps come from the host.
pub struct RunInput {
    /// Application prompt.
    pub input: super::UserInput,
    /// Unique run identity.
    pub run_id: String,
    /// Trace identity of the run report and runtime observers.
    pub trace_id: String,
    /// Independent trace identity of the turn returned in the public outcome.
    pub turn_trace_id: String,
    /// Nonzero 16-digit hexadecimal span ID.
    pub span_id: String,
    /// Beginning of the run.
    pub started: Moment,
    /// Deliver public events along with each group of effects.
    pub stream: bool,
}

impl Start {
    pub(in crate::run_engine::session) fn typed(
        input: RunInput,
        reason: Option<&str>,
        settings: super::RequestSettings,
    ) -> Self {
        let mut trace_details = TraceDetails::typed();
        let prompt = match input.input {
            super::UserInput::Pending => None,
            super::UserInput::Text(text) => Some(Input::Text(text)),
            super::UserInput::Message(message) => {
                let id = super::super::input::prompt_id(&input.run_id);
                Some(Input::Message(Box::new(message.into_message(id))))
            }
            super::UserInput::History(entry) => {
                trace_details.surface = crate::run_engine::session_stream::Surface::direct(entry);
                None
            }
        };
        Self {
            strict_input: settings.strict,
            input: prompt,
            run_id: input.run_id,
            native_tools: settings.native,
            structured_output: settings.structured,
            validate_output: settings.validate,
            tools_disabled: settings.disabled,
            trace_id: input.turn_trace_id,
            report_trace_id: Some(input.trace_id),
            span_id: Some(input.span_id),
            stamp: input.started.into(),
            trace_details,
            aborted: reason.map(|_| CutOff { code: None }),
            ..Self::default()
        }
    }
}

impl AbortStep {
    pub(in crate::run_engine::session) fn typed(
        now: Moment,
        reason: String,
        (model, performed): (Option<CallTiming>, bool),
    ) -> Self {
        let stamp: Stamp = now.into();
        use crate::run_engine::turn::{ModelClose, StreamTail};
        let cleanup = model.as_ref().and_then(|call| call.cleanup.as_ref());
        Self {
            teardown_expired: matches!(cleanup, Some(ModelClose::TeardownTimedOut { .. })),
            tail: matches!(cleanup, Some(ModelClose::Closed)).then(StreamTail::ended),
            model_timing: model.map(|call| call.end(stamp.clone())),
            stamp,
            message: Some(reason),
            performed,
            ..Self::default()
        }
    }
}

impl Packet {
    pub(in crate::run_engine::session) fn attach_messages(&mut self, history: &[Arc<Message>], boundary: usize) {
        if let Some(Ok(response)) = self.end.as_mut().map(|end| &mut end.result) {
            response.messages = history.iter().skip(boundary).cloned().collect();
        }
    }
}

impl super::Session {
    /// Preserve a cancellation that happened before dispatch.
    pub fn start_with_signal(&mut self, input: RunInput, reason: Option<&str>) -> Result<Packet, Error> {
        self.start_configured(input, reason, (self.request_settings, None, None))
    }

    /// Admit a request using the template's output format and an optional host validator.
    pub fn start_request(
        &mut self,
        input: RunInput,
        reason: Option<&str>,
        output: (&super::RequestTemplate, bool),
    ) -> Result<Packet, Error> {
        self.start_accounted(input, reason, (output.0, output.1, None))
    }

    /// Admit a request with the caller's prior usage policy. No port means no prior stop.
    pub fn start_accounted(
        &mut self,
        input: RunInput,
        reason: Option<&str>,
        output: (&super::RequestTemplate, bool, Option<&dyn super::RunAccountingPort>),
    ) -> Result<Packet, Error> {
        let mut settings = self.request_settings;
        settings.structured = output.0.structured();
        settings.validate = output.1;
        settings.strict = output.0.strict();
        let prior = output
            .2
            .and_then(|p| p.usage_stop())
            .map(|p| super::super::commands::PriorUsage {
                usage_required: p.usage_required,
                usage_unavailable: p.usage_unavailable,
                model_call_id: p.report.model_call_id,
            });
        self.start_configured(input, reason, (settings, Some(output.0), prior))
    }

    fn start_configured(
        &mut self,
        input: RunInput,
        reason: Option<&str>,
        (settings, template, prior): (
            super::RequestSettings,
            Option<&super::RequestTemplate>,
            Option<super::super::commands::PriorUsage>,
        ),
    ) -> Result<Packet, Error> {
        self.check_open()?;
        self.boundary = self.state.history.len();
        let queue = input.stream.then(super::RunEvents::typed);
        let mut command = Start::typed(input, reason, settings);
        if let Some(template) = template {
            template.plan_catalog(&mut command);
            command.route = template.target.clone();
            command.request_limit = template.request_limit()?;
        }
        command.usage_stop = prior;
        command.programs = self.programs.as_deref().cloned();
        command.trace_details.hook_message_events = self.hook_message_events;
        if self.state.lifecycle.is_some() {
            let id = self.lifecycle_id();
            let source =
                super::super::lifecycle::instruction_id(&self.agent_id, self.instruction_units).map(str::to_owned);
            command.lifecycle = Some(super::super::lifecycle::Identity::typed(id.to_owned(), source));
        }
        let mut packet = self.state.start_run(command, queue, super::publication::owned)?;
        if let Some(reason) = reason {
            packet.cancelled(reason.to_owned());
        }
        Ok(self.attach_history(packet))
    }
}
