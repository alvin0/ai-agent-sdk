mod attributes;
mod chat;
mod failure;
use attributes::Attributes;
mod tool;
pub(super) use tool::ToolFrame;
mod maintenance;
mod model_output;
use model_output::Output;
mod program;

use failure::host_diagnostic;

use super::{Frame, Surface};
use crate::{
    model::{Message, ToolChoice, UsageCounters},
    run_engine::{
        BrokeOff, Effect, Event, FailureDiagnostic, Fault, ModelEnd, Outcome, Reason, ToolCall, ToolResult,
        protocol::publications::Oversized,
        request_trace::Summary,
        trace::{Kind, SpanRef, Trace},
        wire::WireFault,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Details {
    #[serde(skip)]
    pub(in crate::run_engine) typed: bool,
    #[serde(skip)]
    pub(in crate::run_engine) hook_message_events: bool,
    agent_id: Option<String>,
    agent_name: Option<String>,
    #[serde(default, deserialize_with = "crate::run_engine::trace::optional_label")]
    pub(super) parent_span_id: Option<String>,
    #[serde(default)]
    pub(in crate::run_engine) surface: Surface,
    conversation_id: Option<String>,
    system: Option<String>,
    forced_system: Option<String>,
    reasoning_effort: Option<String>,
    tool_choice: Option<ToolChoice>,
    #[serde(default)]
    tools: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Status {
    Success,
    Error,
    Aborted,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Input<'a> {
    Request(Box<Summary>),
    Arguments(&'a str),
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub(super) enum Span<'a> {
    SpanStart {
        trace: SpanRef,
        at: &'a str,
        name: String,
        kind: Kind,
        attributes: Attributes<'a>,
        #[serde(skip_serializing_if = "Option::is_none")]
        input: Option<Input<'a>>,
    },
    SpanEnd {
        trace: SpanRef,
        at: &'a str,
        status: Status,
        #[serde(skip_serializing_if = "Option::is_none")]
        output: Option<Output<'a>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<&'a UsageCounters>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<Value>,
    },
}

pub(in crate::run_engine) struct Facts<'a> {
    pub(in crate::run_engine) at: &'a str,
    /// How many events come before the start of the run, and how many behind the end of the turn.
    pub(in crate::run_engine) outside: (usize, usize),
    pub(in crate::run_engine) effects: &'a [Effect],
    pub(in crate::run_engine) model: Option<&'a ModelEnd>,
    pub(in crate::run_engine) assistant: Option<&'a Message>,
    pub(in crate::run_engine) marker_reply: bool,
    pub(in crate::run_engine) host_failure: Option<&'a crate::run_engine::failure_span::HostFailure>,
    pub(in crate::run_engine) oversized: Option<&'a Oversized>,
}

pub(super) struct Spans {
    trace: Trace,
    model: String,
    details: Details,
    base_tools: Option<usize>,
    begun: bool,
    /// The consumer knows the end of the turn. The session ends behind it.
    ended: bool,
    trace_closed: bool,
    chat: Option<SpanRef>,
    recent_chat: Option<SpanRef>,
    answer_by_run: bool,
    checkpoint_preview: Option<Box<Summary>>,
    tools: BTreeMap<String, SpanRef>,
    compactions: BTreeMap<String, SpanRef>,
}

impl Spans {
    pub(super) fn team_tools(&mut self, names: impl Iterator<Item = String>) {
        let base = *self.base_tools.get_or_insert(self.details.tools.len());
        self.details.tools.truncate(base);
        self.details.tools.extend(names);
    }

    pub(super) fn new(trace: Trace, model: String, details: Details) -> Self {
        Self {
            trace,
            model,
            details,
            base_tools: None,
            begun: false,
            ended: false,
            trace_closed: false,
            chat: None,
            recent_chat: None,
            answer_by_run: false,
            checkpoint_preview: None,
            tools: BTreeMap::new(),
            compactions: BTreeMap::new(),
        }
    }

    /// Whether the run begins with these events. Without `started` it has not begun yet.
    pub(super) fn begins(&mut self, started: bool) -> bool {
        started && !std::mem::replace(&mut self.begun, true)
    }

    pub(super) fn ends(&mut self) -> bool {
        !std::mem::replace(&mut self.ended, true)
    }

    pub(super) fn begun(&self) -> bool {
        self.begun
    }

    pub(super) fn root(&self) -> &SpanRef {
        self.trace.root()
    }

    pub(super) fn root_start<'a>(&self, at: &'a str) -> Span<'a> {
        let agent = self.details.agent_id.as_deref().unwrap_or("agent");
        let attributes = Attributes::Root {
            operation: Kind::InvokeAgent,
            agent: agent.into(),
            name: self.details.agent_name.as_deref().unwrap_or(agent).into(),
            model: self.model.clone(),
            conversation: self.details.conversation_id.clone(),
        };
        Span::SpanStart {
            trace: self.root().clone(),
            at,
            kind: Kind::InvokeAgent,
            name: format!("invoke_agent {agent}"),
            attributes,
            input: None,
        }
    }

    pub(super) fn report_end<'a>(&mut self, facts: &Facts<'a>, end: super::TurnEnd<'a>, output: &mut Vec<Frame<'a>>) {
        if let super::TurnEnd::Notice(outcome) = end
            && self.begun
            && super::over_ledger(&outcome.reason).is_none()
        {
            self.root_end(facts, outcome, output);
        }
    }

    pub(super) fn root_end<'a>(&mut self, facts: &Facts<'a>, outcome: &'a Outcome, output: &mut Vec<Frame<'a>>) {
        if std::mem::replace(&mut self.trace_closed, true) {
            return;
        }
        let (reason, thrown) = match &outcome.broke_off {
            Some(BrokeOff::Ended(reason)) => (reason, None),
            Some(BrokeOff::Thrown(error)) => (&outcome.reason, Some(error)),
            None => (&outcome.reason, None),
        };
        let status = match reason {
            Reason::Aborted => Status::Aborted,
            Reason::HostFailure { .. } if outcome.hook_aborted => Status::Aborted,
            Reason::Error { .. }
            | Reason::EventBufferOverflow
            | Reason::HistoryLimit { .. }
            | Reason::HostFailure { .. } => Status::Error,
            Reason::Completed
            | Reason::MaxTokens
            | Reason::ConcludedByTool { .. }
            | Reason::BudgetExhausted { .. }
            | Reason::UsageUnavailable { .. } => Status::Success,
        };
        self.end_chat(facts, output);
        if let Some(call) = &outcome.open_tool {
            self.tools.remove(call);
        }
        self.end_active_operations(facts, reason, output);
        let error = match reason {
            _ if thrown.is_some() => thrown.and_then(|error| serde_json::to_value(error).ok()),
            Reason::Error { failure } if failure.is_thrown() => {
                serde_json::to_value(FailureDiagnostic::refused(&failure.message)).ok()
            }
            Reason::Error { failure } => {
                Some(json!({ "type": "ModelError", "message": failure.message, "code": failure.code }))
            }
            Reason::HostFailure { .. } => host_diagnostic(facts),
            Reason::HistoryLimit { message } => serde_json::to_value(FailureDiagnostic::full(message)).ok(),
            _ => None,
        };
        let output_text = if facts.marker_reply {
            crate::agent_mode::control_names::UNCHANGED_ANSWER_MARKER
        } else {
            &outcome.text
        };
        // A turn that broke off has no outcome to show.
        let settled = thrown.is_none() && !reason.is_thrown();
        output.push(Frame::Span(Span::SpanEnd {
            trace: self.root().clone(),
            at: facts.at,
            status,
            usage: outcome.usage.as_deref().filter(|_| settled),
            error,
            output: settled.then_some(Output::Root {
                reason,
                text: output_text,
            }),
        }));
    }

    pub(super) fn events<'a>(
        &mut self,
        events: &'a [Event],
        facts: &Facts<'a>,
        output: &mut Vec<Frame<'a>>,
    ) -> Result<(), WireFault> {
        if let Some((messages, stage)) = facts.effects.iter().find_map(|effect| match effect {
            Effect::CheckpointModel { messages, stage, .. } => Some((messages, *stage)),
            _ => None,
        }) {
            self.checkpoint_preview = Some(self.request_preview(messages, stage));
        }
        let mut ended = false;
        for event in events {
            let closes = matches!(
                event,
                Event::AssistantMessage { .. } | Event::StepEnd { .. } | Event::ToolCall { .. }
            );
            if facts.model.is_some() && closes && !ended {
                self.end_chat(facts, output);
                ended = true;
            }
            self.event(event, facts, output)?;
        }
        if facts.model.is_some() && !ended {
            self.end_chat(facts, output);
        }
        Ok(())
    }

    pub(super) fn model_trace(&self) -> SpanRef {
        self.chat.as_ref().unwrap_or(self.root()).clone()
    }

    fn step_trace(&self) -> SpanRef {
        let chat = self.chat.as_ref().or(self.recent_chat.as_ref());
        chat.unwrap_or(self.root()).clone()
    }

    /// An answer that the run wrote itself belongs to no call of a model.
    fn answer_trace(&self) -> SpanRef {
        if self.answer_by_run {
            return self.root().clone();
        }
        self.step_trace()
    }

    fn event<'a>(&mut self, event: &'a Event, facts: &Facts<'a>, output: &mut Vec<Frame<'a>>) -> Result<(), WireFault> {
        if let Event::ToolResult { call, .. } = event {
            self.end_children(&call.call_id, facts, output);
        }
        let trace = match event {
            Event::StepStart { turn, step, .. } => self.start_chat((*turn, *step), facts, output)?,
            Event::ToolCall { call, recovered } => {
                self.start_tool((call, recovered.then_some(true)), facts.at, output)?
            }
            Event::ToolResult { call, .. } => self.tools.get(&call.call_id).unwrap_or(self.root()).clone(),
            Event::Usage { .. }
            | Event::UsageProgress { .. }
            | Event::TextDelta { .. }
            | Event::TextEnd { .. }
            | Event::ReasoningDelta { .. }
            | Event::ImageDelta { .. } => self.model_trace(),
            Event::StepEnd { .. } => self.step_trace(),
            Event::AssistantMessage { by_model, .. } => {
                self.answer_by_run = !by_model;
                self.answer_trace()
            }
            Event::AssistantText { .. } | Event::AssistantReasoning { .. } | Event::AssistantNativeTool { .. } => {
                self.answer_trace()
            }
            Event::ApprovalRequest { .. } | Event::TurnStart { .. } => self.root().clone(),
            Event::AssistantReplacement { .. }
            | Event::UserInputRequest { .. }
            | Event::UserInputResponse { .. }
            | Event::HookSystemMessage { .. } => {
                output.push(Frame::Untraced(event));
                return Ok(());
            }
        };
        output.push(Frame::Core { event, trace });
        if let (Event::StepStart { .. }, Some(request)) = (event, facts.oversized) {
            self.refuse_chat(&request.failure, facts, output);
        }
        if let Event::ToolResult { call, result, .. } = event {
            self.end_tool((call, result), facts.at, output);
        }
        Ok(())
    }
}

impl Details {
    pub(in crate::run_engine) fn typed() -> Self {
        Self {
            typed: true,
            ..Self::default()
        }
    }
}
