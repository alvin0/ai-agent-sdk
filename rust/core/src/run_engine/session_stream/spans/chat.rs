//! The span of a model call.
use super::{Attributes, Facts, Frame, Input, Span, Spans, Status, model_output};
use crate::{
    model::ToolChoice,
    run_engine::{
        Effect, Fault, ModelFailure, ModelStage,
        request_trace::{RequestTrace, Summary},
        trace::{Kind, SpanRef},
        wire::WireFault,
    },
};

impl Spans {
    pub(super) fn start_chat<'a>(
        &mut self,
        (turn, step): (u32, u32),
        facts: &Facts<'a>,
        output: &mut Vec<Frame<'a>>,
    ) -> Result<SpanRef, WireFault> {
        let trace = self.trace.child(Kind::Chat).map_err(WireFault::Run)?;
        let sent = facts.effects.iter().find_map(|effect| match effect {
            Effect::Model { messages, stage, .. } => Some((Some(messages), *stage)),
            Effect::DispatchModel { stage, .. } => Some((None, *stage)),
            _ => None,
        });
        let refused = || {
            facts
                .oversized
                .map(|request| (request.messages.as_ref(), request.stage))
        };
        let (messages, stage) = sent.or_else(refused).ok_or(WireFault::Run(Fault::CompletionKind))?;
        let summary = match messages {
            Some(messages) => self.request_preview(messages, stage),
            None => self
                .checkpoint_preview
                .take()
                .ok_or(WireFault::Run(Fault::CompletionKind))?,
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

    pub(super) fn request_preview(&self, messages: &crate::run_engine::Messages, stage: ModelStage) -> Box<Summary> {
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
    pub(in crate::run_engine::session_stream) fn refuse_chat<'a>(
        &mut self,
        failure: &ModelFailure,
        facts: &Facts<'a>,
        output: &mut Vec<Frame<'a>>,
    ) {
        let Some(trace) = self.chat.take() else { return };
        self.recent_chat = Some(trace.clone());
        output.push(Frame::Span(Span::SpanEnd {
            trace,
            at: facts.at,
            status: Status::Error,
            usage: None,
            output: None,
            error: Some(failure.span_error()),
        }));
    }

    pub(super) fn end_chat<'a>(&mut self, facts: &Facts<'a>, output: &mut Vec<Frame<'a>>) {
        let Some(trace) = self.chat.take() else { return };
        self.recent_chat = Some(trace.clone());
        let rejected = facts.model.and_then(|end| end.rejected.as_ref());
        let status = match facts.model.map(|end| end.finish.as_str()) {
            _ if rejected.is_some() => Status::Error,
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
            usage: facts.model.and_then(|end| end.streamed.as_deref()),
            output: summary,
            error: rejected
                .or(facts.model.and_then(|end| end.failure.as_ref()))
                .map(ModelFailure::span_error),
        }));
    }
}
