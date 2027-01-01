//! The answer that a run asks for when a budget is spent. Its tools are disabled.
use super::{
    AgentRun, Fault, HistoryEvent, ModelStage, Reason, Step,
    protocol::ModelFailure,
    request_retry::RetryRound,
    step_budget::Budget,
    turn::{AssistantDraft, Round},
};
use crate::{
    agent_loop::request_limits::MAX_FREE_REQUEST_RETRIES,
    model::{ContentBlock, ExtraFields},
    provider_http::policy::js_trim,
};
use serde_json::json;

const EMPTY: &str = concat!(
    "Your last reply contained no answer. Tools are disabled now. Write the answer for the user now, in text, ",
    "from the evidence already gathered, and state what could not be checked.",
);

impl AgentRun {
    pub(super) fn force_budget_answer(&mut self, step: &mut Step, budget: Budget) -> Result<(), Fault> {
        self.budget.forcing = Some(budget);
        self.budget.retried_empty = false;
        self.request_budget_answer(step)
    }

    fn request_budget_answer(&mut self, step: &mut Step) -> Result<(), Fault> {
        self.model_stage = ModelStage::ForcedFinal;
        self.forget_answered_tools();
        self.injected.open = false;
        self.project_injected(step);
        self.steps = self.steps.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.render_memory()?;
        self.resolve_context(step)
    }

    /// Whether this request only writes the answer. A run without tools works in its answer stage.
    pub(super) fn answers_only(&self) -> bool {
        match self.model_stage {
            ModelStage::ForcedFinal => true,
            ModelStage::Final => self.work_stage == ModelStage::Process,
            ModelStage::Standard | ModelStage::Process => false,
        }
    }

    /// An answer has a fixed number of requests. The one that follows an empty reply gets no other.
    pub(super) fn answer_requests_spent(&self) -> bool {
        self.answers_only() && (self.budget.retried_empty || self.retries.granted() >= MAX_FREE_REQUEST_RETRIES)
    }

    fn answered(&self) -> bool {
        let image = self
            .history
            .last()
            .is_some_and(|message| message.role == "assistant" && super::model_output::has_image(message));
        image || !js_trim(&self.text).is_empty()
    }

    fn asks_once_more(&self) -> bool {
        self.token_stop.is_none() && !self.usage_required && !self.answer_requests_spent()
    }

    /// Whether the run asks again because its last reply had no answer. The model reads that reply,
    /// the consumer does not get it as a message.
    pub(super) fn repeats_empty_answer(&self, finish: &str) -> bool {
        self.model_stage == ModelStage::ForcedFinal && finish == "stop" && !self.answered() && self.asks_once_more()
    }

    pub(super) fn finish_budget_answer(&mut self, step: &mut Step, finish: &str) -> Result<(), Fault> {
        if self.repeats_empty_answer(finish) {
            return self.ask_for_answer(step);
        }
        let answered = self.answered();
        self.end_budget_answer(step, answered)
    }

    fn end_budget_answer(&mut self, step: &mut Step, answered: bool) -> Result<(), Fault> {
        let reason = Reason::BudgetExhausted {
            budget: self.budget.forcing.ok_or(Fault::CompletionKind)?,
            forced_final_answer: answered,
            trigger: self.budget.trigger,
        };
        self.consider_terminal(step, reason)
    }

    fn ask_for_answer(&mut self, step: &mut Step) -> Result<(), Fault> {
        let message = self.message(
            "user",
            vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), json!(EMPTY))]),
            }],
            json!({"kind":"app","producer":"forced-answer-empty"}),
        );
        step.history.push(HistoryEvent::User {
            message: message.clone(),
        });
        self.history.push(message);
        self.budget.retried_empty = true;
        self.request_budget_answer(step)
    }

    /// A model that only calls tools gave no answer. The other failures end the run.
    pub(super) fn is_unanswered(&self, failure: &ModelFailure) -> bool {
        self.model_stage == ModelStage::ForcedFinal && failure.code == ModelFailure::DISABLED_CALL
    }

    pub(super) fn fail_unanswered(&mut self, step: &mut Step, round: RetryRound) -> Result<(), Fault> {
        if self.asks_once_more() {
            self.keep_unpublished(step, round);
            return self.ask_for_answer(step);
        }
        self.commit_failed_round(step, round.draft, round.usage);
        self.text = Default::default();
        self.end_budget_answer(step, false)
    }

    fn keep_unpublished(&mut self, step: &mut Step, round: RetryRound) {
        if round.draft.blocks.is_empty() {
            return;
        }
        self.record_assistant(
            step,
            AssistantDraft {
                assembly: round.draft,
                usage: round.usage,
                interrupted: false,
                sanitized: false,
            },
        );
        self.recent_tool_results.clear();
    }

    /// The text of the reply that ends the run. An answer without text leaves none.
    pub(super) fn take_reply_text(&mut self, blocks: &[ContentBlock]) {
        if let Some(text) = Round::message_text(blocks) {
            self.text = text.into_owned().into();
        } else if self.model_stage == ModelStage::ForcedFinal {
            self.text = Default::default();
        }
    }
}
