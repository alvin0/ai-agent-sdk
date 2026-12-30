//! Gate user-requested retries before committing an interrupted assistant message.
use super::{
    AgentRun, Effect, Fault, Phase, Reason, Step,
    model_assembly::Assembly,
    protocol::{ModelFailure, RetryDecision},
    turn::{AssistantDraft, text_ends},
};
use crate::{agent_loop::request_limits::MAX_FREE_REQUEST_RETRIES, model::UsageCounters};

#[derive(Default)]
pub(super) struct RetryCounts {
    consecutive: u32,
    granted: u32,
}

impl RetryCounts {
    pub(super) const fn granted(&self) -> u32 {
        self.granted
    }

    pub(super) fn retrying(&self) -> bool {
        self.consecutive > 0 && self.granted > 0
    }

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
        self.close_failed_round(step, &draft);
        self.review_failed_round(step, RetryRound { failure, draft, usage })
    }

    /// Decide about a request that failed, also about one that nobody sent.
    pub(super) fn review_failed_round(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        self.retries.consecutive = self.retries.consecutive.checked_add(1).ok_or(Fault::IdExhausted)?;
        if self.usage_required || self.token_stop.is_some() || self.answer_requests_spent() {
            return self.fail_request(step, round);
        }
        if round.failure.code == crate::leaf::CONTEXT_WINDOW_EXCEEDED_CODE {
            return self.recover_overflow(step, round);
        }
        self.dispatch_error_hook(step, round)
    }

    pub(super) fn dispatch_error_hook(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        if !self.config.hooks.on_request_error {
            if self.session_operations {
                self.imply_hook(super::observation::hooks::Hook::RequestError);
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

    pub(super) fn retry_request(
        &mut self,
        step: &mut Step,
        decision: RetryDecision,
        failure: Option<Box<ModelFailure>>,
    ) -> Result<(), Fault> {
        let Phase::RequestRetry(mut round) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        if let Some(failure) = failure {
            round.failure = *failure;
        }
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
        // The hook can take the time that is left.
        if !self.answers_only() && !self.confirmation_window() && self.work_time_spent() {
            return self.finish_work_time(step);
        }
        self.next_request(step, spends_step)
    }

    pub(super) fn awaiting_retry(&self) -> bool {
        matches!(self.phase, Phase::RequestRetry(_))
    }

    /// An abort while the hook decides keeps the failed request, as a refusal of the hook does.
    pub(super) fn abort_retry(&mut self, step: &mut Step) {
        if matches!(self.phase, Phase::RequestRetry(_))
            && let Phase::RequestRetry(round) = std::mem::replace(&mut self.phase, Phase::Ready)
        {
            self.commit_failed_round(step, round.draft, round.usage);
        }
    }

    /// Close the failed request before asking for a retry.
    fn close_failed_round(&self, step: &mut Step, draft: &Assembly) {
        if self.config.emit_events && !draft.blocks.is_empty() {
            text_ends(step, draft, true);
            step.reply = Some(std::sync::Arc::new(crate::model::Message {
                role: "assistant".into(),
                content: draft.blocks.clone(),
                extra: Default::default(),
            }));
        }
        // The step of a reply with calls ends after its tools, and these calls never run.
        if self.answers_only() || !draft.blocks.iter().any(|block| block.kind == "tool-call") {
            self.emit_step_end(step);
        }
    }

    pub(super) fn commit_failed_round(&mut self, step: &mut Step, draft: Assembly, usage: Option<UsageCounters>) {
        self.take_reply_text(&draft.blocks);
        if !draft.blocks.is_empty() {
            self.history_needs_pairing |= draft.blocks.iter().any(|block| block.kind == "tool-call");
            self.publish_assistant(
                step,
                AssistantDraft {
                    assembly: draft,
                    usage,
                    interrupted: false,
                    sanitized: false,
                },
            );
        }
    }

    pub(super) fn fail_request(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        if self.is_unanswered(&round.failure) {
            return self.fail_unanswered(step, round);
        }
        let RetryRound { failure, draft, usage } = round;
        self.commit_failed_round(step, draft, usage);
        let spent = matches!(self.token_stop, Some(super::token_budget::Stop::Exhausted));
        // A request that only writes the answer tells its own failure.
        let reason = if spent && !self.answers_only() {
            self.token_stop = None;
            Reason::BudgetExhausted {
                budget: super::step_budget::Budget::Tokens,
                forced_final_answer: false,
                trigger: None,
            }
        } else {
            Reason::Error { failure }
        };
        self.leave_failure(step, reason)
    }
}
