//! Retain the forced answer across a bounded confirmation window.
use crate::{
    model::Message,
    run_engine::{AgentRun, Effect, Fault, HistoryEvent, Phase, Reason, Step, step_budget::Budget},
};
use std::sync::Arc;

pub(in crate::run_engine) struct Window {
    remaining: u8,
    origin: Reason,
    forced: Forced,
}

struct Forced {
    answer: String,
    message: Option<std::sync::Arc<Message>>,
    /// The id of the confirmation prompt.
    prompt: Option<String>,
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
        self.confirmation.is_some()
    }

    pub(in crate::run_engine) fn confirm_after_budget(
        &mut self,
        step: &mut Step,
        reason: &Reason,
    ) -> Result<bool, Fault> {
        let asks = match &self.deep {
            Some(run) => run.gate.completion().is_none() && !run.left,
            None => self.config.finalize_tools.is_some(),
        };
        if !asks
            || self.config.finalize_steps == 0
            || self.token_stop.is_some()
            || self.shortage.next_request
            || self.usage_required
            || self.injected.count() != 0
            || crate::provider_http::policy::js_trim(&self.text).is_empty()
            || !Window::can_open(reason, self.step_budget_spent())
        {
            return Ok(false);
        }
        if self.deep.is_none() {
            step.effects.push(Effect::FinalPrompt {
                id: self.next_id()?,
                proposed: crate::run_engine::protocol::Proposed {
                    text: self.text.to_string(),
                    reason: reason.clone(),
                },
            });
            self.phase = Phase::FinalPrompt(reason.clone());
            return Ok(true);
        }
        self.open_confirmation(step, reason.clone(), None)?;
        Ok(true)
    }

    /// The caller of the turn gave its instruction, or the answer stands without one.
    pub(in crate::run_engine) fn accept_final_prompt(
        &mut self,
        step: &mut Step,
        prompt: Option<Arc<Message>>,
    ) -> Result<(), Fault> {
        let Phase::FinalPrompt(reason) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        match prompt {
            Some(prompt) => self.open_confirmation(step, reason, Some(prompt)),
            None => self.complete_turn(step, reason),
        }
    }

    fn open_confirmation(
        &mut self,
        step: &mut Step,
        origin: Reason,
        prompt: Option<Arc<Message>>,
    ) -> Result<(), Fault> {
        let message = self
            .history
            .iter()
            .rev()
            .find(|message| message.role == "assistant")
            .cloned();
        if let Some(run) = &mut self.deep
            && message.as_deref().and_then(super::answer::message_id).is_some()
        {
            run.gate.keep_draft(self.text.to_string(), run.generation);
        }
        self.model_stage = self.work_stage;
        if let Some(message) = prompt {
            self.history.push(message.clone());
            step.history.push(HistoryEvent::User { message });
        } else {
            self.append_advice(step, "deep-mode-self-check", crate::mode::setup::FINALIZE);
        }
        let prompt = self.history.last().and_then(|row| super::answer::message_id(row));
        self.confirmation = Some(Box::new(Window {
            remaining: self.config.finalize_steps,
            origin,
            forced: Forced {
                answer: self.text.to_string(),
                message,
                prompt: prompt.map(str::to_owned),
            },
        }));
        self.continue_confirmation(step)
    }

    pub(in crate::run_engine) fn continue_confirmation(&mut self, step: &mut Step) -> Result<(), Fault> {
        let window = self.confirmation.as_mut().ok_or(Fault::CompletionKind)?;
        if window.reserve() {
            return self.next_request(step, true);
        }
        // The last request brought no answer.
        let spent = Reason::BudgetExhausted {
            budget: Budget::Steps,
            forced_final_answer: false,
            trigger: None,
        };
        self.consider_terminal(step, spent)
    }

    /// The caller of a turn only confirms an answer that the model wrote behind its instruction.
    pub(in crate::run_engine) fn leave_confirmation(&mut self, step: &mut Step, terminal: Reason) -> Result<(), Fault> {
        let answered =
            matches!(terminal, Reason::Completed) && !crate::provider_http::policy::js_trim(&self.text).is_empty();
        if self.deep.is_none() && answered {
            step.effects.push(Effect::FinalConfirmed { id: self.next_id()? });
            self.phase = Phase::FinalConfirmed(terminal);
            return Ok(());
        }
        let confirmed = self.deep.as_ref().is_some_and(|run| run.gate.completion().is_some());
        self.close_confirmation(step, terminal, confirmed)
    }

    pub(in crate::run_engine) fn accept_confirmation(&mut self, step: &mut Step, confirmed: bool) -> Result<(), Fault> {
        let Phase::FinalConfirmed(terminal) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        self.close_confirmation(step, terminal, confirmed)
    }
}

impl AgentRun {
    fn close_confirmation(&mut self, step: &mut Step, terminal: Reason, confirmed: bool) -> Result<(), Fault> {
        let window = self.confirmation.take().ok_or(Fault::CompletionKind)?;
        let (reason, restore) = window.result(confirmed, terminal, &self.text);
        if let Some(Forced {
            answer,
            message,
            prompt,
        }) = restore
        {
            self.text = answer.into();
            if let Some(original) = message {
                let first_new = self.confirmation_start(prompt.as_deref());
                self.restore_forced_answer(step, original, first_new)?;
            }
        }
        self.end_turn(step, reason, false)
    }

    /// The first message of the confirmation. A compaction can take the prompt away, and then
    /// only messages of the confirmation follow its summary.
    fn confirmation_start(&self, prompt: Option<&str>) -> usize {
        let is_prompt = |row: &std::sync::Arc<Message>| prompt.is_some() && super::answer::message_id(row) == prompt;
        let last = self.history.iter().rposition(is_prompt);
        last.or_else(|| self.history.iter().rposition(|row| is_checkpoint(row)))
            .map_or(self.history.len(), |index| index + 1)
    }

    fn restore_forced_answer(
        &mut self,
        step: &mut Step,
        original: std::sync::Arc<Message>,
        first_new: usize,
    ) -> Result<(), Fault> {
        use crate::run_engine::{Event, protocol::HistoryTarget};
        let last_message = self.history.iter().rev().find(|message| message.role == "assistant");
        if last_message.and_then(|row| super::answer::message_id(row)) == super::answer::message_id(&original) {
            return Ok(());
        }
        let source = original.extra.get("source").cloned().ok_or(Fault::InvalidModelOutput)?;
        let replacement = self.message("assistant", original.content.clone(), source);
        let mut targets = Vec::new();
        let mut position = None;
        for (index, message) in self.history.iter().enumerate().skip(first_new) {
            if caller_message(message) {
                continue;
            }
            let prior = super::answer::message_id(message).ok_or(Fault::InvalidHistorySnapshot)?;
            targets.push(prior.to_owned());
            position.get_or_insert(index);
        }
        let mut index = 0;
        self.history.retain(|message| {
            let retain = index < first_new || caller_message(message);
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
        self.show_answer(step, &replacement);
        if self.config.emit_events {
            step.events.push(Event::AssistantMessage {
                message: replacement,
                by_model: false,
            });
        }
        Ok(())
    }

    pub(in crate::run_engine) fn confirmation_decline(
        &self,
        tool: &str,
    ) -> Result<Option<crate::run_engine::ToolOutcome>, Fault> {
        let Some(window) = &self.confirmation else {
            return Ok(None);
        };
        // A tool with a budget has none left here.
        let exempt = self.tool_catalog.get(tool).is_some_and(|tool| tool.budget_exempt);
        let allowed = match &self.config.finalize_tools {
            Some(tools) if self.deep.is_none() => tools.iter().any(|name| name == tool),
            _ => tool == super::SUBMIT,
        };
        if allowed && exempt {
            return Ok(None);
        }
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

fn is_checkpoint(message: &Message) -> bool {
    let producer = message.extra.get("source").and_then(|source| source.get("producer"));
    producer
        .and_then(serde_json::Value::as_str)
        .is_some_and(|producer| producer.starts_with("agent-compaction:"))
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
                    prompt: Some("prompt".into()),
                },
            };
            let (reason, restore) = window.result(false, terminal, "replacement");
            assert_eq!(matches!(reason, Reason::Aborted), aborted);
            assert_eq!(
                restore.map(|forced| (forced.answer, forced.prompt)),
                Some(("retained".into(), Some("prompt".to_owned())))
            );
        }
    }
}
