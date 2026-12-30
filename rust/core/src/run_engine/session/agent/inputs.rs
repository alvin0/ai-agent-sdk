//! Typed command construction and terminal history projection shared by agents and teams.
use super::super::{Input, TraceDetails, commands::CutOff};
use super::{AbortStep, Arc, CallTiming, JsonSession, Message, Moment, Packet, Receipts, RunInput, Stamp, Start};

impl Start {
    pub(in crate::run_engine::session) fn typed(
        input: RunInput,
        reason: Option<&str>,
        settings: super::RequestSettings,
    ) -> Self {
        Self {
            run_id: input.run_id,
            native_tools: settings.native,
            structured_output: settings.structured,
            validate_output: settings.validate,
            tools_disabled: settings.disabled,
            trace_id: input.trace_id,
            span_id: Some(input.span_id),
            stamp: input.started.into(),
            input: Some(Input::Text(input.text)),
            trace_details: TraceDetails::typed(),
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
        Self {
            model_timing: model.map(|call| call.end(stamp.clone())),
            stamp,
            message: Some(reason),
            performed,
            ..Self::default()
        }
    }
}

impl JsonSession {
    pub(in crate::run_engine::session) fn charge_typed(&mut self, receipts: &Receipts) {
        if let Some(call) = &receipts.model
            && let Some(budget) = self
                .active
                .as_mut()
                .and_then(|active| active.run.budget.tokens.as_mut())
        {
            budget.begin_charge(&call.id);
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
