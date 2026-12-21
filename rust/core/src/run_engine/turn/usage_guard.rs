//! A usage requirement closes the turn before any tool body can run.
use super::announce_tool;
use crate::run_engine::{step_budget::Budget, token_budget::Stop};
use crate::{
    accounting::policy::UsageDiagnostic,
    model::{ContentBlock, ExtraFields},
    run_engine::{AgentRun, Fault, ModelFailure, Reason, Step, ToolCall, ToolResult},
};
use serde_json::json;

impl AgentRun {
    pub(in crate::run_engine) fn stop_for_usage(&mut self, step: &mut Step, calls: Vec<ToolCall>) -> Result<(), Fault> {
        let reason = if matches!(self.token_stop, Some(Stop::Exhausted)) {
            Decline::Tokens
        } else {
            Decline::Required
        };
        self.decline_after_usage(step, calls, reason)?;
        let diagnostic = UsageDiagnostic::Required;
        self.consider_terminal(
            step,
            Reason::Error {
                failure: ModelFailure::local(diagnostic.code(), diagnostic.message().into()),
            },
        )
    }
    pub(in crate::run_engine) fn stop_for_token_ceiling(
        &mut self,
        step: &mut Step,
        calls: Vec<ToolCall>,
        stop: Stop,
    ) -> Result<(), Fault> {
        let reason = match stop {
            Stop::Exhausted => {
                self.decline_after_usage(step, calls, Decline::Tokens)?;
                Reason::BudgetExhausted {
                    budget: Budget::Tokens,
                    forced_final_answer: false,
                    trigger: None,
                }
            }
            Stop::Unavailable { model_call_id } => Reason::UsageUnavailable { model_call_id },
        };
        self.consider_terminal(step, reason)
    }

    fn decline_after_usage(&mut self, step: &mut Step, calls: Vec<ToolCall>, reason: Decline) -> Result<(), Fault> {
        let declined = !calls.is_empty();
        let (code, text) = reason.details();
        for call in calls {
            announce_tool(step, &call, self.config.emit_events);
            self.publish_tool_result(step, call, (tool_result(&text, code), (false, true)))?;
        }
        if declined {
            self.emit_step_end(step);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Decline {
    Tokens,
    Required,
}

impl Decline {
    fn details(self) -> (&'static str, String) {
        use crate::agent_loop::schedule_policy;
        match self {
            Self::Tokens => ("tokens", schedule_policy::token_budget_decline_text()),
            Self::Required => ("usage-required", schedule_policy::usage_required_decline_text()),
        }
    }
}

fn tool_result(text: &str, reason: &str) -> ToolResult {
    ToolResult {
        is_error: false,
        error: None,
        meta: Some(json!({ "declined": true, "reason": reason })),
        content: vec![ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([("text".into(), text.into())]),
        }],
        value: None,
        additional_context: Vec::new(),
        concludes_turn: None,
    }
}
