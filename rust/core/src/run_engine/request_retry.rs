//! Gate user-requested retries before committing an interrupted assistant message.
use super::{
    AgentRun, Effect, Fault, Phase, Reason, Step,
    model_assembly::Assembly,
    protocol::{ModelFailure, RetryDecision},
    turn::{AssistantDraft, Round, text_ends},
};
use crate::{agent_loop::request_limits::MAX_FREE_REQUEST_RETRIES, model::UsageCounters};

#[derive(Default)]
pub(super) struct RetryCounts {
    consecutive: u32,
    granted: u32,
}

impl RetryCounts {
    pub(super) fn recovered(&mut self) {
        self.consecutive = 0;
    }
}

pub(super) struct RetryRound {
    pub(super) failure: ModelFailure,
    pub(super) draft: Assembly,
    pub(super) usage: Option<UsageCounters>,
}

impl AgentRun {
    pub(super) fn review_request_error(
        &mut self,
        step: &mut Step,
        failure: ModelFailure,
        (draft, usage): (Assembly, Option<UsageCounters>),
    ) -> Result<(), Fault> {
        self.retries.consecutive = self.retries.consecutive.checked_add(1).ok_or(Fault::IdExhausted)?;
        let round = RetryRound { failure, draft, usage };
        if self.usage_required || self.token_stop.is_some() {
            return self.fail_request(step, round);
        }
        if round.failure.code == "CONTEXT_WINDOW_EXCEEDED" {
            return self.recover_overflow(step, round);
        }
        self.dispatch_error_hook(step, round)
    }

    pub(super) fn dispatch_error_hook(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        if !self.config.hooks.on_request_error {
            if self.session_operations {
                self.hook_operations.record(super::report::Status::Success);
            }
            return self.fail_request(step, round);
        }
        step.effects.push(Effect::RequestError {
            id: self.next_id()?,
            step: self.steps,
            turn: self.config.turn,
            failure: round.failure.clone(),
            consecutive_failures: self.retries.consecutive,
            retries: self.retries.granted,
        });
        self.phase = Phase::RequestRetry(Box::new(round));
        Ok(())
    }

    pub(super) fn retry_request(&mut self, step: &mut Step, decision: RetryDecision) -> Result<(), Fault> {
        let Phase::RequestRetry(round) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        match decision {
            RetryDecision::Fail => self.fail_request(step, *round),
            RetryDecision::Retry => self.dispatch_retry(step, *round),
        }
    }

    pub(super) fn dispatch_retry(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        let spends_step = self.retries.granted >= MAX_FREE_REQUEST_RETRIES;
        if spends_step && self.step_budget_spent() {
            return self.fail_request(step, round);
        }
        self.retries.granted = self.retries.granted.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.next_request(step, spends_step)
    }

    fn fail_request(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        if let Some(text) = Round::message_text(&round.draft.blocks) {
            self.text = text.into_owned().into();
        }
        if self.config.emit_events {
            text_ends(step, &round.draft, true);
        }
        self.emit_step_end(step);
        if !round.draft.blocks.is_empty() {
            self.history_needs_pairing |= round.draft.blocks.iter().any(|block| block.kind == "tool-call");
            self.publish_assistant(
                step,
                AssistantDraft {
                    assembly: round.draft,
                    usage: round.usage,
                    interrupted: false,
                    sanitized: false,
                },
            );
        }
        let reason = if matches!(self.token_stop, Some(super::token_budget::Stop::Exhausted)) {
            self.token_stop = None;
            Reason::BudgetExhausted {
                budget: super::step_budget::Budget::Tokens,
                forced_final_answer: false,
                trigger: None,
            }
        } else {
            Reason::Error { failure: round.failure }
        };
        self.consider_terminal(step, reason)
    }
}
