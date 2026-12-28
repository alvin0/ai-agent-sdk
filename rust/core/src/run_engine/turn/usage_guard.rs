//! A run ends here when its usage is unknown or its tokens are spent.
use crate::run_engine::{step_budget::Budget, token_budget::Stop};
use crate::{
    accounting::policy::UsageDiagnostic,
    run_engine::{AgentRun, Fault, ModelFailure, Reason, Step},
};

impl AgentRun {
    pub(in crate::run_engine) fn stop_for_usage(&mut self, step: &mut Step) -> Result<(), Fault> {
        let diagnostic = UsageDiagnostic::Required;
        self.consider_terminal(
            step,
            Reason::Error {
                failure: ModelFailure::local(diagnostic.code(), diagnostic.message().into()),
            },
        )
    }

    pub(in crate::run_engine) fn stop_for_token_ceiling(&mut self, step: &mut Step, stop: Stop) -> Result<(), Fault> {
        let reason = match stop {
            Stop::Exhausted => Reason::BudgetExhausted {
                budget: Budget::Tokens,
                forced_final_answer: false,
                trigger: None,
            },
            Stop::Unavailable { model_call_id } => Reason::UsageUnavailable { model_call_id },
        };
        self.consider_terminal(step, reason)
    }
}
