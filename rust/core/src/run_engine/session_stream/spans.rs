mod attributes;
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
        Effect, Event, Fault, ModelEnd, ModelFailure, ModelStage, Outcome, Reason, ToolCall, ToolResult,
        request_trace::{RequestTrace, Summary},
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
    agent_id: Option<String>,
    agent_name: Option<String>,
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
    pub(in crate::run_engine) effects: &'a [Effect],
    pub(in crate::run_engine) model: Option<&'a ModelEnd>,
    pub(in crate::run_engine) assistant: Option<&'a Message>,
    pub(in crate::run_engine) marker_reply: bool,
    pub(in crate::run_engine) host_failure: Option<&'a crate::run_engine::failure_span::HostFailure>,
}

pub(super) struct Spans {
    trace: Trace,
    model: String,
    details: Details,
    chat: Option<SpanRef>,
    recent_chat: Option<SpanRef>,
    checkpoint_preview: Option<Box<Summary>>,
    tools: BTreeMap<String, SpanRef>,
    compactions: BTreeMap<String, SpanRef>,
}

impl Spans {
    pub(super) fn new(trace: Trace, model: String, details: Details) -> Self {
        Self {
            trace,
            model,
            details,
            chat: None,
            recent_chat: None,
            checkpoint_preview: None,
            tools: BTreeMap::new(),
            compactions: BTreeMap::new(),
        }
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

    pub(super) fn root_end<'a>(&mut self, facts: &Facts<'a>, outcome: &'a Outcome, output: &mut Vec<Frame<'a>>) {
        let status = match outcome.reason {
            Reason::Aborted => Status::Aborted,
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
        self.end_active_operations(facts, output);
        let error = match &outcome.reason {
            Reason::Error { failure } => {
                Some(json!({ "type": "ModelError", "message": failure.message, "code": failure.code }))
            }
            Reason::HostFailure { .. } => host_diagnostic(facts),
            _ => None,
        };
        let output_text = if facts.marker_reply {
            crate::agent_mode::control_names::UNCHANGED_ANSWER_MARKER
        } else {
            &outcome.text
        };
        output.push(Frame::Span(Span::SpanEnd {
            trace: self.root().clone(),
            at: facts.at,
            status,
            usage: outcome.usage.as_deref(),
            error,
            output: Some(Output::Root {
                reason: &outcome.reason,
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

    fn event<'a>(&mut self, event: &'a Event, facts: &Facts<'a>, output: &mut Vec<Frame<'a>>) -> Result<(), WireFault> {
        if let Event::ToolResult { call, .. } = event {
            self.end_children(&call.call_id, facts, output);
        }
        let trace = match event {
            Event::StepStart { turn, step } => self.start_chat((*turn, *step), facts, output)?,
            Event::ToolCall { call } => self.start_tool(call, facts.at, output)?,
            Event::ToolResult { call, .. } => self.tools.get(&call.call_id).unwrap_or(self.root()).clone(),
            Event::Usage { .. }
            | Event::UsageProgress { .. }
            | Event::TextDelta { .. }
            | Event::TextEnd { .. }
            | Event::ReasoningDelta { .. }
            | Event::ImageDelta { .. } => self.chat.as_ref().unwrap_or(self.root()).clone(),
            Event::StepEnd { .. }
            | Event::AssistantMessage { .. }
            | Event::AssistantText { .. }
            | Event::AssistantReasoning { .. }
            | Event::AssistantNativeTool { .. } => self
                .chat
                .as_ref()
                .or(self.recent_chat.as_ref())
                .unwrap_or(self.root())
                .clone(),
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
        if let Event::ToolResult { call, result, .. } = event {
            self.end_tool((call, result), facts.at, output);
        }
        Ok(())
    }

    fn start_chat<'a>(
        &mut self,
        (turn, step): (u32, u32),
        facts: &Facts<'a>,
        output: &mut Vec<Frame<'a>>,
    ) -> Result<SpanRef, WireFault> {
        let trace = self.trace.child(Kind::Chat).map_err(WireFault::Run)?;
        let (summary, stage) = match facts
            .effects
            .iter()
            .find(|effect| matches!(effect, Effect::Model { .. } | Effect::DispatchModel { .. }))
        {
            Some(Effect::Model { messages, stage, .. }) => (self.request_preview(messages, *stage), *stage),
            Some(Effect::DispatchModel { stage, .. }) => (
                self.checkpoint_preview
                    .take()
                    .ok_or(WireFault::Run(Fault::CompletionKind))?,
                *stage,
            ),
            _ => return Err(WireFault::Run(Fault::CompletionKind)),
        };
        let attributes = Attributes::Chat {
            operation: Kind::Chat,
            model: self.model.clone(),
            turn,
            step,
            forced_final: stage == ModelStage::ForcedFinal,
            reasoning: self.details.reasoning_effort.clone(),
            phase: stage.as_str(),
        };
        self.chat = Some(trace.clone());
        output.push(Frame::Span(Span::SpanStart {
            trace: trace.clone(),
            at: facts.at,
            kind: Kind::Chat,
            name: format!("chat {}", self.model),
            attributes,
            input: Some(Input::Request(summary)),
        }));
        Ok(trace)
    }

    fn request_preview(&self, messages: &crate::run_engine::Messages, stage: ModelStage) -> Box<Summary> {
        let disabled = ToolChoice::Mode("none".into());
        let forced = stage == ModelStage::ForcedFinal;
        let added = (forced && self.details.forced_system.is_none())
            .then(|| crate::agent_loop::content::forced(self.details.system.as_deref().unwrap_or_default()));
        let tool_choice = if forced || (stage == ModelStage::Final && !self.details.tools.is_empty()) {
            Some(&disabled)
        } else {
            self.details.tool_choice.as_ref()
        };
        Box::new(
            RequestTrace {
                system: if forced {
                    added.as_deref().or(self.details.forced_system.as_deref())
                } else {
                    self.details.system.as_deref()
                },
                tools: &self.details.tools,
                tool_choice,
                messages,
            }
            .summary(),
        )
    }

    /// End the span of a model call that the run may not have.
    pub(super) fn refuse_chat<'a>(&mut self, failure: &ModelFailure, facts: &Facts<'a>, output: &mut Vec<Frame<'a>>) {
        let Some(trace) = self.chat.take() else { return };
        output.push(Frame::Span(Span::SpanEnd {
            trace,
            at: facts.at,
            status: Status::Error,
            usage: None,
            output: None,
            error: Some(failure.span_error()),
        }));
    }

    fn end_chat<'a>(&mut self, facts: &Facts<'a>, output: &mut Vec<Frame<'a>>) {
        let Some(trace) = self.chat.take() else { return };
        self.recent_chat = Some(trace.clone());
        let status = match facts.model.map(|end| end.finish.as_str()) {
            Some("error") => Status::Error,
            Some("aborted") | None => Status::Aborted,
            _ => Status::Success,
        };
        let summary = facts
            .assistant
            .map(|message| model_output::summarize(message, facts.marker_reply));
        output.push(Frame::Span(Span::SpanEnd {
            trace,
            at: facts.at,
            status,
            usage: facts.model.and_then(|end| end.usage.as_deref()),
            output: summary,
            error: facts
                .model
                .and_then(|end| end.failure.as_ref())
                .map(ModelFailure::span_error),
        }));
    }
}
