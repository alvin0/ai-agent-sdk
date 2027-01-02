//! What follows a reply: its tools, another request or the end of the turn.
use super::{AgentRun, Fault, ModelStage, Phase, Reason, Step, ToolCall};
use crate::run_engine::{ToolSurface, token_budget::Stop};

impl AgentRun {
    pub(super) fn reply_failure(
        &self,
        assembled: &super::Assembly,
        has_calls: bool,
        valid: bool,
    ) -> Option<super::ModelFailure> {
        self.validation_stage()
            .failure(has_calls, valid)
            .or_else(|| (!assembled.usable_calls()).then(super::ModelFailure::unusable_call))
    }

    pub(in crate::run_engine) fn finish_model(
        &mut self,
        step: &mut Step,
        finish: &str,
        calls: Vec<ToolCall>,
    ) -> Result<(), Fault> {
        self.apply_deep_steering()?;
        // An adapter can add its own finish kinds. Only the kinds named here change
        // what follows, any other reply runs its tools or ends the turn.
        match finish {
            "aborted" => self.consider_terminal(step, Reason::Aborted),
            "max-tokens" if !self.usage_required || self.answers_only() => {
                self.consider_terminal(step, Reason::MaxTokens)
            }
            _ if calls.is_empty() => self.finish_without_calls(step, finish),
            _ if self.has_tool_surface() => self.start_calls(step, calls),
            _ if self.usage_required => self.stop_for_usage(step),
            _ => {
                self.history_needs_pairing = true;
                self.consider_terminal(step, Reason::Completed)
            }
        }
    }

    /// Whether the reply leads to its tools or completes the turn. A limit, a missing usage and the
    /// final request for a structured answer come before that.
    pub(super) fn goes_on_after(&self, finish: &str, no_calls: bool) -> bool {
        let unavailable = matches!(self.token_stop, Some(Stop::Unavailable { .. }));
        let stops = match finish {
            "aborted" => true,
            "max-tokens" if !self.usage_required => true,
            _ if self.usage_required => no_calls || !self.has_tool_surface(),
            _ => no_calls && (unavailable || self.model_stage == ModelStage::Process),
        };
        !stops && !self.answers_only()
    }

    fn has_tool_surface(&self) -> bool {
        match self.tool_surface {
            ToolSurface::Direct => true,
            ToolSurface::Catalog { native } | ToolSurface::Disabled { native } => {
                native || self.refresh.advertised.unwrap_or_else(|| !self.tool_catalog.is_empty())
            }
        }
    }

    /// The scheduler also closes the calls that a spent budget refuses.
    fn start_calls(&mut self, step: &mut Step, calls: Vec<ToolCall>) -> Result<(), Fault> {
        if self.refresh.advertised.take().is_some() {
            return self.load_batch(step, calls);
        }
        if self.config.use_tool_scheduler || self.usage_required || self.token_stop.is_some() {
            return self.schedule_tools(step, calls);
        }
        self.phase = Phase::Tools(calls);
        self.issue_tools(step)
    }

    fn finish_without_calls(&mut self, step: &mut Step, finish: &str) -> Result<(), Fault> {
        if self.usage_required {
            return self.stop_for_usage(step);
        }
        let stops = match &self.token_stop {
            Some(Stop::Unavailable { .. }) => true,
            Some(Stop::Exhausted) => self.model_stage == ModelStage::Process,
            None => false,
        };
        if stops && let Some(stop) = self.token_stop.take() {
            return self.stop_for_token_ceiling(step, stop);
        }
        match self.model_stage {
            ModelStage::ForcedFinal => self.finish_budget_answer(step, finish),
            ModelStage::Process => self.finish_structured_process(step),
            _ if self.continue_for_steering() => self.continue_with_input(step),
            _ => self.consider_terminal(step, Reason::Completed),
        }
    }

    pub(in crate::run_engine) fn continue_for_steering(&self) -> bool {
        self.injected.extending()
            && !self.has_completion_gate()
            && !self.step_budget_spent()
            && self.token_stop.is_none()
            && !self.recovers_answer()
    }
}
