//! Retain the forced answer across a bounded confirmation window.
use crate::{
    model::Message,
    run_engine::{AgentRun, Fault, Reason, Step},
};

pub(super) struct Window {
    remaining: u8,
    origin: Reason,
    forced: Forced,
}

struct Forced {
    answer: String,
    message: Option<std::sync::Arc<Message>>,
    /// The journal prefix predates the confirmation prompt.
    first_new_message: usize,
}

impl Window {
    fn can_open(reason: &Reason, work_spent: bool) -> bool {
        match reason {
            Reason::Completed => work_spent,
            Reason::BudgetExhausted {
                forced_final_answer, ..
            } => *forced_final_answer,
            _ => false,
        }
    }

    fn reserve(&mut self) -> bool {
        let Some(remaining) = self.remaining.checked_sub(1) else {
            return false;
        };
        self.remaining = remaining;
        true
    }

    fn result(self, confirmed: bool, terminal: Reason, current: &str) -> (Reason, Option<Forced>) {
        let keep = confirmed
            && matches!(terminal, Reason::Completed)
            && !crate::provider_http::policy::js_trim(current).is_empty();
        let reason = if matches!(terminal, Reason::Aborted) {
            terminal
        } else {
            self.origin
        };
        let restore = (!keep).then_some(self.forced);
        (reason, restore)
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn confirmation_window(&self) -> bool {
        self.deep.as_ref().is_some_and(|run| run.finalization.is_some())
    }

    pub(in crate::run_engine) fn confirm_after_budget(
        &mut self,
        step: &mut Step,
        reason: &Reason,
    ) -> Result<bool, Fault> {
        let work_spent = self.step_budget_spent();
        let Some(run) = &mut self.deep else { return Ok(false) };
        if run.finalization.is_some()
            || run.gate.completion().is_some()
            || self.config.finalize_steps == 0
            || self.token_stop.is_some()
            || self.usage_required
            || self.injected.count() != 0
            || crate::provider_http::policy::js_trim(&self.text).is_empty()
            || !Window::can_open(reason, work_spent)
        {
            return Ok(false);
        }
        let message = self
            .history
            .iter()
            .rev()
            .find(|message| message.role == "assistant")
            .cloned();
        let remembered = message
            .as_deref()
            .and_then(super::answer::message_id)
            .map(str::to_owned);
        if remembered.is_some() {
            run.gate.keep_draft(self.text.to_string(), run.generation);
            run.draft_id = remembered;
        }
        run.finalization = Some(Window {
            remaining: self.config.finalize_steps,
            origin: reason.clone(),
            forced: Forced {
                answer: self.text.to_string(),
                message,
                first_new_message: self.history.len() + 1,
            },
        });
        self.model_stage = crate::run_engine::ModelStage::Standard;
        self.append_advice(step, "deep-mode-self-check", crate::mode::setup::FINALIZE);
        self.continue_confirmation(step)?;
        Ok(true)
    }

    pub(in crate::run_engine) fn continue_confirmation(&mut self, step: &mut Step) -> Result<(), Fault> {
        let run = self.deep.as_mut().ok_or(Fault::CompletionKind)?;
        let window = run.finalization.as_mut().ok_or(Fault::CompletionKind)?;
        if window.reserve() {
            return self.next_request(step, true);
        }
        let origin = window.origin.clone();
        self.consider_terminal(step, origin)
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn finish_confirmation(
        &mut self,
        step: &mut Step,
        terminal: Reason,
    ) -> Result<Reason, Fault> {
        let run = self.deep.as_mut().ok_or(Fault::CompletionKind)?;
        let window = run.finalization.take().ok_or(Fault::CompletionKind)?;
        let (reason, restore) = window.result(run.gate.completion().is_some(), terminal, &self.text);
        if let Some(Forced {
            answer,
            message,
            first_new_message,
        }) = restore
        {
            self.text = answer.into();
            if let Some(original) = message {
                self.restore_forced_answer(step, original, first_new_message)?;
            }
        }
        Ok(reason)
    }

    fn restore_forced_answer(
        &mut self,
        step: &mut Step,
        original: std::sync::Arc<Message>,
        first_new_message: usize,
    ) -> Result<(), Fault> {
        use crate::run_engine::{Event, HistoryEvent, protocol::HistoryTarget};
        let last_message = self.history.iter().rev().find(|message| message.role == "assistant");
        if last_message.and_then(|row| super::answer::message_id(row)) == super::answer::message_id(&original) {
            return Ok(());
        }
        let source = original.extra.get("source").cloned().ok_or(Fault::InvalidModelOutput)?;
        let replacement = self.message("assistant", original.content.clone(), source);
        let mut targets = Vec::new();
        let mut position = None;
        for (index, message) in self.history.iter().enumerate().skip(first_new_message) {
            if caller_message(message) {
                continue;
            }
            let prior = super::answer::message_id(message).ok_or(Fault::InvalidHistorySnapshot)?;
            targets.push(prior.to_owned());
            position.get_or_insert(index);
        }
        let mut index = 0;
        self.history.retain(|message| {
            let retain = index < first_new_message || caller_message(message);
            index += 1;
            retain
        });
        let position = position.unwrap_or(self.history.len()).min(self.history.len());
        self.history.insert(position, replacement.clone());
        if !targets.is_empty() {
            step.replacements
                .push((step.history.len(), HistoryTarget::VisibleSet(targets)));
        }
        step.history.push(HistoryEvent::Assistant {
            message: replacement.clone(),
            usage: None,
            interrupted: None,
            omitted_images: None,
        });
        if self.config.emit_events {
            step.events.push(Event::AssistantMessage { message: replacement });
        }
        Ok(())
    }

    pub(in crate::run_engine) fn confirmation_decline(
        &self,
        tool: &str,
    ) -> Result<Option<crate::run_engine::ToolOutcome>, Fault> {
        let Some(window) = self.deep.as_ref().and_then(|run| run.finalization.as_ref()) else {
            return Ok(None);
        };
        if tool == super::SUBMIT {
            return Ok(None);
        }
        use crate::run_engine::step_budget::Budget;
        let cause = match &window.origin {
            Reason::BudgetExhausted { budget, .. } => *budget,
            _ => Budget::Steps,
        };
        let cause = serde_json::to_value(cause).map_err(|_| Fault::InvalidConfig)?;
        let shaped = crate::agent_loop::schedule_policy::decline(&cause);
        let shaped: crate::run_engine::ToolResult = serde_json::from_value(shaped).map_err(|_| Fault::InvalidConfig)?;
        Ok(Some(crate::run_engine::ToolOutcome {
            content: Some(shaped.content),
            meta: shaped.meta,
            budget_declined: true,
            ..crate::run_engine::ToolOutcome::default()
        }))
    }
}

fn caller_message(message: &Message) -> bool {
    message
        .extra
        .get("source")
        .and_then(|source| source.get("kind"))
        .and_then(serde_json::Value::as_str)
        == Some("user")
}

#[cfg(test)]
mod tests {
    use super::{Forced, Reason, Window};
    use crate::run_engine::{ModelFailure, step_budget::Budget};

    #[test]
    fn failures_restore_the_forced_answer_and_only_abort_replaces_the_reason() {
        for terminal in [
            Reason::Completed,
            Reason::Error {
                failure: ModelFailure::local("SERVER", "fixture failed".into()),
            },
            Reason::Aborted,
        ] {
            let aborted = matches!(terminal, Reason::Aborted);
            let window = Window {
                remaining: 2,
                origin: Reason::BudgetExhausted {
                    budget: Budget::Steps,
                    forced_final_answer: true,
                    trigger: None,
                },
                forced: Forced {
                    answer: "retained".into(),
                    message: None,
                    first_new_message: 5,
                },
            };
            let (reason, restore) = window.result(false, terminal, "replacement");
            assert_eq!(matches!(reason, Reason::Aborted), aborted);
            assert_eq!(
                restore.map(|forced| (forced.answer, forced.first_new_message)),
                Some(("retained".into(), 5))
            );
        }
    }
}
