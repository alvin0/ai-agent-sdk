//! Consume the last regular work-step allowance before requesting a tools-off report.
use super::{AgentRun, Fault, HistoryEvent, ModelStage, Reason, SlotId, Step, ToolOutcome};
use crate::{
    execution::{policy::budget_reminders, reminders::ToolReminderBudget},
    model::{ContentBlock, ExtraFields},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

const EMPTY: &str = concat!(
    "Your last reply contained no answer. Tools are disabled now. Write the answer for the user now, in text, ",
    "from the evidence already gathered, and state what could not be checked.",
);

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine) enum Budget {
    Steps,
    ToolCalls,
    Tokens,
    ToolCallCycle,
    RepeatedToolCall,
    ConsecutiveToolErrors,
    Time,
}

impl Budget {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Steps => "steps",
            Self::ToolCalls => "tool-calls",
            Self::Tokens => "tokens",
            Self::ToolCallCycle => "tool-call-cycle",
            Self::RepeatedToolCall => "repeated-tool-call",
            Self::ConsecutiveToolErrors => "consecutive-tool-errors",
            Self::Time => "time",
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    forcing: Option<Budget>,
    trigger: Option<super::protocol::BudgetTrigger>,
    guard: Option<Budget>,
    retried_empty: bool,
    declined: bool,
    charged: u32,
    thresholds: Vec<f64>,
    sent: f64,
    overdue: f64,
    step_reminder: bool,
    last_tool_notice: Option<String>,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ToolBudgetPolicy {
    #[default]
    ForceFinalAnswer,
    Stop,
    Continue,
}

#[derive(Clone, Deserialize)]
#[serde(try_from = "Vec<f64>")]
pub(super) struct Reminders(Vec<f64>);

impl TryFrom<Vec<f64>> for Reminders {
    type Error = Fault;

    fn try_from(thresholds: Vec<f64>) -> Result<Self, Fault> {
        if thresholds
            .iter()
            .any(|&value| !crate::tool::definition::positive_safe_integer(value))
        {
            return Err(Fault::InvalidConfig);
        }
        Ok(Self(thresholds))
    }
}

impl State {
    pub(super) fn set_reminders(&mut self, limit: Option<f64>, reminders: &Reminders) {
        self.thresholds = limit.map_or_else(Vec::new, |maximum| {
            budget_reminders(reminders.0.iter().copied(), maximum)
        });
    }

    pub(super) fn new(limit: Option<f64>) -> Self {
        let thresholds = limit.map_or_else(Vec::new, |limit| budget_reminders([32.0, 16.0, 6.0], limit));
        Self {
            thresholds,
            ..Self::default()
        }
    }
}

impl AgentRun {
    pub(super) fn next_model(&mut self, step: &mut Step) -> Result<(), Fault> {
        if let Some(stop) = self.token_stop.take() {
            return self.stop_for_token_ceiling(step, vec![], stop);
        }
        if self.confirmation_window() {
            return self.continue_confirmation(step);
        }
        if self.step_budget_spent() {
            if self.config.tool_budget_policy == ToolBudgetPolicy::Stop {
                return self.consider_terminal(
                    step,
                    Reason::BudgetExhausted {
                        budget: Budget::Steps,
                        forced_final_answer: false,
                        trigger: None,
                    },
                );
            }
            return self.force_budget_answer(step, Budget::Steps);
        }
        if self.steps != 0 && self.work_time_spent() {
            return self.finish_work_time(step);
        }
        self.step_budget_notice(step);
        self.model_stage = self.work_stage;
        self.next_request(step, true)
    }

    pub(super) fn work_time_spent(&self) -> bool {
        self.work_clock.as_ref().is_some_and(super::work_clock::Clock::expired)
    }

    fn finish_work_time(&mut self, step: &mut Step) -> Result<(), Fault> {
        if self.config.tool_budget_policy == ToolBudgetPolicy::Stop {
            self.consider_terminal(
                step,
                Reason::BudgetExhausted {
                    budget: Budget::Time,
                    forced_final_answer: false,
                    trigger: None,
                },
            )
        } else {
            self.force_budget_answer(step, Budget::Time)
        }
    }

    pub(super) fn step_budget_spent(&self) -> bool {
        self.config
            .max_turns
            .is_some_and(|maximum| u64::from(self.work_steps) >= maximum)
    }

    pub(super) fn force_budget_answer(&mut self, step: &mut Step, budget: Budget) -> Result<(), Fault> {
        self.budget.forcing = Some(budget);
        self.request_budget_answer(step)
    }

    fn request_budget_answer(&mut self, step: &mut Step) -> Result<(), Fault> {
        self.model_stage = ModelStage::ForcedFinal;
        self.project_injected(step);
        self.steps = self.steps.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.resolve_context(step)
    }

    pub(super) fn decline_tool_budget(&mut self, exempt: bool) -> Option<ToolOutcome> {
        if exempt
            || self.config.tool_budget_policy == ToolBudgetPolicy::Continue
            || self
                .config
                .max_tool_calls
                .is_none_or(|limit| f64::from(self.budget.charged) < limit)
        {
            return None;
        }
        self.budget.declined = true;
        Some(ToolOutcome {
            content: Some(vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([(
                    "text".into(),
                    json!(crate::agent_loop::schedule_policy::tool_budget_decline_text()),
                )]),
            }]),
            meta: Some(json!({"declined": true, "reason": "tool-calls"})),
            budget_declined: true,
            ..ToolOutcome::default()
        })
    }

    pub(super) fn charge_tool_budget(&mut self, slot: SlotId) -> Result<(), Fault> {
        if self.config.max_tool_calls.is_some() {
            let name = self.policy_name(slot)?;
            if self.tool_catalog.get(&name).is_some_and(|tool| !tool.budget_exempt) {
                self.budget.charged = self.budget.charged.checked_add(1).ok_or(Fault::IdExhausted)?;
            }
        }
        Ok(())
    }

    pub(super) fn program_budget_remaining(&self) -> Option<u32> {
        let maximum = self
            .config
            .max_tool_calls
            .filter(|_| self.config.tool_budget_policy != ToolBudgetPolicy::Continue)?;
        let remaining = (maximum - f64::from(self.budget.charged)).max(0.0);
        if remaining > f64::from(u32::MAX) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Validated integral tool count in range"
        )]
        Some(remaining as u32)
    }

    pub(super) fn charge_program_tools(&mut self, charged: u32) -> Result<(), Fault> {
        self.budget.charged = self.budget.charged.checked_add(charged).ok_or(Fault::IdExhausted)?;
        Ok(())
    }

    pub(super) fn set_guard_stop(&mut self, stop: Option<Budget>) {
        self.budget.guard = stop;
    }

    pub(super) fn continue_after_tool_budget(&mut self, step: &mut Step) -> Result<(), Fault> {
        let guard = self.budget.guard.take();
        if self.report_reserve_reached && self.token_stop.is_none() && !self.confirmation_window() {
            let trigger = super::protocol::BudgetTrigger::ReportReserve;
            if self.config.tool_budget_policy == ToolBudgetPolicy::Stop {
                return self.consider_terminal(
                    step,
                    Reason::BudgetExhausted {
                        budget: Budget::Tokens,
                        forced_final_answer: false,
                        trigger: Some(trigger),
                    },
                );
            }
            self.budget.trigger = Some(trigger);
            return self.force_budget_answer(step, Budget::Tokens);
        }
        let limit = match (self.budget.declined, guard) {
            (_, Some(Budget::ToolCallCycle)) => Some(Budget::ToolCallCycle),
            (true, _) => Some(Budget::ToolCalls),
            (false, reason) => reason,
        };
        self.budget.declined = false;
        let Some(limit) = limit else {
            self.tool_budget_notice(step);
            return self.next_model(step);
        };
        if self.config.tool_budget_policy == ToolBudgetPolicy::Stop {
            self.consider_terminal(
                step,
                Reason::BudgetExhausted {
                    budget: limit,
                    forced_final_answer: false,
                    trigger: None,
                },
            )
        } else {
            self.force_budget_answer(step, limit)
        }
    }

    fn tool_budget_notice(&mut self, step: &mut Step) {
        let Some(limit) = self.config.max_tool_calls else {
            return;
        };
        let facts = ToolReminderBudget {
            limit,
            used: f64::from(self.budget.charged),
            sent: self.budget.sent,
            overdue_sent: self.budget.overdue,
            hard_limit: self.config.tool_budget_policy != ToolBudgetPolicy::Continue,
        };
        let cursor = facts.next_cursor(&self.budget.thresholds);
        let Some(text) = facts.notice(cursor) else { return };
        if cursor < 0.0 {
            self.budget.overdue = -cursor;
        } else {
            self.budget.sent = cursor;
        }
        let message = self.advice("tool-loop-budget-guard", &text);
        let prior = self.budget.last_tool_notice.take();
        self.budget.last_tool_notice = message
            .extra
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        if let Some(prior) = prior
            && let Some(visible) = self
                .history
                .iter_mut()
                .find(|visible| visible.extra.get("id").and_then(serde_json::Value::as_str) == Some(prior.as_str()))
        {
            *visible = message.clone();
            step.replacements.push((
                step.history.len(),
                super::protocol::HistoryTarget::VisibleMessage(prior),
            ));
        } else {
            self.history.push(message.clone());
        }
        step.history.push(HistoryEvent::User { message });
    }

    pub(super) fn step_budget_notice(&mut self, step: &mut Step) {
        let Some(limit) = self.config.max_turns else { return };
        let remaining = limit - u64::from(self.work_steps);
        if !self.budget.step_reminder && self.work_steps > 0 && remaining <= 2 {
            self.budget.step_reminder = true;
            self.append_advice(
                step,
                "tool-loop-step-guard",
                &crate::execution::reminders::step_notice(remaining),
            );
        }
    }

    pub(super) fn append_advice(&mut self, step: &mut Step, producer: &str, text: &str) {
        let message = self.advice(producer, text);
        self.history.push(message.clone());
        step.history.push(HistoryEvent::User { message });
    }

    fn advice(&mut self, producer: &str, text: &str) -> std::sync::Arc<crate::model::Message> {
        if matches!(
            producer,
            "tool-loop-token-guard" | "tool-loop-step-guard" | "tool-loop-budget-guard"
        ) {
            self.queue_notice("budget-warning", || text.to_owned());
        }
        self.message(
            "user",
            vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), text.into())]),
            }],
            json!({"kind":"app", "producer": producer}),
        )
    }

    pub(super) fn finish_budget_answer(&mut self, step: &mut Step) -> Result<(), Fault> {
        let image = self
            .history
            .last()
            .is_some_and(|message| message.role == "assistant" && super::model_output::has_image(message));
        let answered = image || !crate::provider_http::policy::js_trim(&self.text).is_empty();
        if !answered && let Some(stop) = self.token_stop.take() {
            return self.stop_for_token_ceiling(step, vec![], stop);
        }
        if answered || self.budget.retried_empty {
            return self.consider_terminal(
                step,
                Reason::BudgetExhausted {
                    budget: self.budget.forcing.ok_or(Fault::CompletionKind)?,
                    forced_final_answer: answered,
                    trigger: self.budget.trigger,
                },
            );
        }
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
}
