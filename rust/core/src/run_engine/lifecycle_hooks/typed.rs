//! Typed registrations and replies enter the same registry and resolution as captured bindings.
use super::{Decision, HookId, OnFailure, Outcome, Output, Receipt, dispatch};
use crate::run_engine::{
    Completion, EffectId,
    agent::{Cancel, Error},
};
use std::time::Duration;

pub use super::Decision as HookDecision;
pub use super::Event as HookEvent;
use super::data::HookData;
use serde::Serialize;

/// One lifecycle registration. Defaults to foreground execution, all subjects and ignored failures.
#[derive(Clone, Debug)]
pub struct Hook {
    label: Option<String>,
    event: HookEvent,
    matcher: Option<String>,
    pattern: Option<String>,
    background: bool,
    timeout: Option<Duration>,
    failure: Option<OnFailure>,
}

impl Hook {
    /// Subscribe to one event. By default the deadline is 60 seconds.
    pub fn new(event: HookEvent) -> Self {
        Self {
            event,
            label: None,
            matcher: None,
            pattern: None,
            background: false,
            timeout: None,
            failure: None,
        }
    }

    /// Identify this callback in diagnostics and failure messages. Defaults to the event and registration index.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.label = Some(id.into());
        self
    }

    /// Whether this event participates in a direct call inside an existing session scope.
    pub fn attached(&self, entry: crate::run_engine::agent::DirectEntry) -> bool {
        self.event.attached(entry)
    }
    /// Whether the host needs to retain validated arguments for this registration.
    pub fn uses_tool_call(&self) -> bool {
        matches!(
            self.event,
            HookEvent::PreToolUse
                | HookEvent::PermissionRequest
                | HookEvent::PermissionDenied
                | HookEvent::PostToolUse
                | HookEvent::PostToolUseFailure
        )
    }

    /// Match one subject or a pipe-separated list. "*" and omission both match all.
    pub fn matcher(mut self, matcher: impl Into<String>) -> Self {
        self.pattern = None;
        self.matcher = Some(matcher.into());
        self
    }

    /// Match a subject with an ECMAScript pattern instead of a list of names.
    /// No flags are applied. An invalid expression fails at session creation.
    pub fn regex(mut self, pattern: impl Into<String>) -> Self {
        self.matcher = None;
        self.pattern = Some(pattern.into());
        self
    }

    /// Pattern to compile on the host. Absent when using a list of names.
    pub fn pattern(&self) -> Option<&str> {
        self.pattern.as_deref()
    }

    /// Run without blocking the session. Only messages and additional context are delivered later.
    /// Defaults to false. Dropping the session cancels outstanding background work.
    pub fn background(mut self, enabled: bool) -> Self {
        self.background = enabled;
        self
    }

    /// Whether a matching handler runs in the background. Defaults to false.
    pub fn is_background(&self) -> bool {
        self.background
    }

    /// Use a separate deadline for this handler. Defaults to 60 seconds.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Choose how to treat callback errors and timeouts. Defaults to Ignore.
    pub fn on_failure(mut self, policy: OnFailure) -> Self {
        self.failure = Some(policy);
        self
    }

    pub(in crate::run_engine) fn registry(hooks: &[Self]) -> Result<Vec<dispatch::Hook>, Error> {
        hooks.iter().map(Self::capture).collect()
    }

    fn capture(&self) -> Result<dispatch::Hook, Error> {
        let timeout = self
            .timeout
            .map(|time| u32::try_from(time.as_nanos().div_ceil(1_000_000)))
            .transpose()
            .map_err(|_| Error::config("invalid hook timeout"))?;
        Ok(dispatch::Hook::Capture(
            self.event,
            self.failure,
            self.background,
            self.matcher.clone(),
            self.pattern.is_some(),
            timeout,
            self.label.clone(),
        ))
    }
}

/// Input shared by the selected handlers, before applying any of their answers.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct HookInput {
    #[serde(flatten)]
    pub(super) data: std::sync::Arc<HookData>,
    /// Worker identity, absent on a lead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// Worker type, absent on a lead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    /// Turn number when the event belongs to a turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u32>,
    /// Step number when the event belongs to a step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
    /// The lifecycle point being processed.
    #[serde(skip)]
    pub event: HookEvent,
    /// Session shared across turns. Absent for a manually constructed handler input.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// Run that requested the hook. Absent outside a run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// The field used by the matcher. Absent for prompt and stop hooks.
    #[serde(skip)]
    pub subject: Option<String>,
    /// Original submitted text, only for UserPromptSubmit.
    #[serde(skip)]
    pub prompt: Option<String>,
    /// The most recent assistant text, for Stop and SubagentStop.
    #[serde(skip)]
    pub last_assistant_message: Option<String>,
    /// A signal for work launched by the handler. Cancelled when its scope ends.
    #[serde(skip)]
    pub cancel: Cancel,
}

/// A handler result. By default the run continues without changes.
#[derive(Default)]
pub struct HookOutput(pub(super) Output);

impl HookInput {
    /// Synthesize a session start input when invoking a handler independently of a session.
    pub fn session_start(source: impl Into<String>) -> Self {
        Self::new(HookData::SessionStart { source: source.into() })
    }
}

impl HookOutput {
    /// Message for the caller, absent by default.
    pub fn message(&self) -> Option<&str> {
        self.0.system_message.as_deref()
    }

    /// Additional context for the model, absent by default.
    pub fn context(&self) -> Option<&str> {
        self.0.additional_context.as_deref()
    }

    /// Publish one event to the application only. Defaults to no message.
    pub fn system_message(mut self, text: impl Into<String>) -> Self {
        self.0.system_message = Some(text.into());
        self
    }

    /// Supply additional context to the model. Omitted by default.
    pub fn additional_context(mut self, text: impl Into<String>) -> Self {
        self.0.additional_context = Some(text.into());
        self
    }

    /// Replace the submitted prompt. The original is preserved by default.
    pub fn updated_prompt(mut self, text: impl Into<String>) -> Self {
        self.0.updated_prompt = Some(text.into());
        self
    }

    /// Block a prompt or request a continuation at Stop. Defaults to no decision.
    pub fn block(mut self, reason: impl Into<String>) -> Self {
        self.0.decision = Some(Decision::Block);
        self.0.reason = Some(reason.into());
        self
    }

    /// Terminate the run after this event. Defaults to continuing.
    pub fn stop(mut self, reason: impl Into<String>) -> Self {
        self.0.proceed = Some(false);
        self.0.stop_reason = Some(reason.into());
        self
    }
}

/// One selected callback. The registry supplies its ordinal and deadline.
pub struct HookCall {
    match_regex: bool,
    /// True for a detached task. Its receipt is delivered to the session after the wave.
    pub background: bool,
    /// Receipt key for this handler.
    pub ticket: HookTicket,
    /// Zero-based index in the registration list.
    pub slot: usize,
    /// Time allowed for this callback, 60 seconds by default.
    pub timeout: Duration,
    /// A fresh cancellation scope and the original event data.
    pub input: HookInput,
}

/// A response associated with the registry that requested it.
pub struct HookReply(Receipt);

impl HookReply {
    pub(in crate::run_engine) fn background(answers: Vec<Self>) -> dispatch::Background {
        dispatch::Background(answers.into_iter().map(|answer| answer.0).collect())
    }
}

/// Binds one callback outcome to its registration.
pub struct HookTicket(HookId);

impl HookTicket {
    /// Return the callback's result, or None if its timer elapsed.
    pub fn resolve(self, result: Option<Result<HookOutput, Error>>) -> HookReply {
        let timed_out = result.is_none();
        let output = result
            .and_then(Result::ok)
            .map(|value| super::Returned::Typed(Box::new(value.capture(self.0))));
        HookReply(Receipt {
            id: self.0,
            result: Outcome {
                output,
                timed_out,
                aborted: false,
                window: None,
            },
        })
    }
}

/// All handlers selected for one lifecycle point. Answers resolve in registration order.
pub struct HookBatch {
    pub(super) resume: super::calls::Resume,
    reply: dispatch::Reply,
    id: EffectId,
    /// Start each selected handler before waiting for the wave.
    pub calls: Vec<HookCall>,
}

impl HookBatch {
    pub(in crate::run_engine) fn admission(effect: crate::run_engine::Effect) -> Result<Self, Error> {
        let crate::run_engine::Effect::LifecycleAdmission {
            id,
            request,
            conversation_id,
            run_id,
            agent_id,
            agent_type,
            turn,
            step,
        } = effect
        else {
            return Err(Error::host("missing lifecycle admission"));
        };
        let (wave, payload) = request.typed();
        let mut input = HookInput::from_request(payload)?;
        input.agent_id = input.agent_id.or(agent_id);
        input.agent_type = input.agent_type.or(agent_type);
        input.turn = turn;
        input.step = step;
        input.conversation_id = Some(conversation_id);
        input.run_id = Some(run_id);
        Self::wave(id, wave, input)
    }

    pub(in crate::run_engine) fn shutdown(
        id: EffectId,
        request: super::admission::Request,
        conversation_id: String,
        (agent_id, agent_type): (Option<String>, Option<String>),
    ) -> Result<Self, Error> {
        let (wave, payload) = request.typed();
        let mut input = HookInput::from_request(payload)?;
        input.agent_id = agent_id;
        input.agent_type = agent_type;
        input.conversation_id = Some(conversation_id);
        Self::wave(id, wave, input)
    }

    pub(in crate::run_engine) fn wave(
        id: EffectId,
        wave: dispatch::Wave,
        mut template: HookInput,
    ) -> Result<Self, Error> {
        template.subject = wave.subject;
        if let Some(worker) = wave.member {
            template.agent_id = Some(worker.agent_id);
            template.agent_type = Some(worker.agent_type);
        }
        let mut calls = Vec::with_capacity(wave.handlers.len());
        for handler in wave.handlers {
            let id = handler.id;
            let slot = usize::try_from(id.0).map_err(|_| Error::host("invalid hook slot"))?;
            let input = HookInput {
                cancel: Cancel::new(),
                ..template.clone()
            };
            calls.push(HookCall {
                background: handler.background,
                match_regex: handler.match_regex,
                ticket: HookTicket(id),
                slot,
                timeout: Duration::from_millis(handler.timeout_ms.into()),
                input,
            });
        }
        Ok(Self {
            id,
            calls,
            reply: dispatch::Reply::foreground(Vec::new()),
            resume: super::calls::Resume::Admission,
        })
    }

    /// Take all matching calls, remembering which replies will arrive separately.
    /// The test callback is invoked only for pattern registrations with a subject.
    pub fn select(&mut self, mut test: impl FnMut(usize, &str) -> Result<bool, Error>) -> Result<Vec<HookCall>, Error> {
        use crate::team::host_receipts::{Channel, select};
        let mut selected = Vec::with_capacity(self.calls.len());
        for call in self.calls.drain(..) {
            let matched = !call.match_regex || test(call.slot, call.input.subject.as_deref().unwrap_or_default())?;
            match select(matched, call.background) {
                Channel::Unmatched => {
                    self.reply.unmatched.push(call.ticket.0);
                    continue;
                }
                Channel::Background => self.reply.background.push(call.ticket.0),
                Channel::Foreground => {}
            }
            selected.push(call);
        }
        Ok(selected)
    }

    /// Return all foreground receipts to the requesting operation.
    pub fn complete(mut self, answers: Vec<HookReply>) -> Completion {
        self.reply.receipts = answers.into_iter().map(|answer| answer.0).collect();
        self.resume.complete(self.id, self.reply)
    }
}
