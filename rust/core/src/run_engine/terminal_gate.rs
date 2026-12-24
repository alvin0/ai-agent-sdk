//! Turn completion callbacks can add app context while work capacity remains.
use super::lifecycle_hooks::stop::Consumer;
use super::{AgentRun, Effect, Fault, HistoryEvent, Phase, Reason, Step, protocol::loose};
use crate::model::Message;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Hook {
    BeforeCompletion,
    OnTurnEnd,
}

#[derive(Debug)]
pub enum Decision {
    Continue {
        messages: Value,
    },
    Yield,
    /// The hook answered, but with no word that changes the end of the turn.
    End,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Fields {
    kind: Value,
    messages: Value,
}

impl<'de> Deserialize<'de> for Decision {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let Fields { kind, messages } = loose::fields(decoder)?;
        Ok(match kind.as_str() {
            Some("continue") => Self::Continue { messages },
            Some("yield") => Self::Yield,
            _ => Self::End,
        })
    }
}

pub(super) struct Gate {
    hook: Hook,
    reason: Reason,
    previous_history: usize,
    can_continue: bool,
}

impl AgentRun {
    pub(super) fn consider_terminal(&mut self, step: &mut Step, reason: Reason) -> Result<(), Fault> {
        if self.confirmation_window() {
            let reason = self.finish_confirmation(step, reason)?;
            return self.end_turn(step, reason, false);
        }
        if self.confirm_after_budget(step, &reason)? {
            return Ok(());
        }
        let can_continue =
            matches!(reason, Reason::Completed) && !self.step_budget_spent() && self.token_stop.is_none();
        if can_continue && self.config.hooks.before_completion {
            self.issue_terminal_hook(step, reason, (Hook::BeforeCompletion, true))
        } else {
            self.after_before_completion(step, reason, can_continue)
        }
    }

    fn after_before_completion(&mut self, step: &mut Step, reason: Reason, can_continue: bool) -> Result<(), Fault> {
        if can_continue && self.lifecycle.is_some() && self.deep.as_ref().is_none_or(|run| run.completion().is_some()) {
            self.lifecycle_stop(step, reason, Consumer::BeforeTurnEnd)
        } else {
            self.end_turn(step, reason, can_continue)
        }
    }

    pub(super) fn end_turn(&mut self, step: &mut Step, reason: Reason, can_continue: bool) -> Result<(), Fault> {
        if self.config.hooks.needs_turn_end() {
            self.issue_terminal_hook(step, reason, (Hook::OnTurnEnd, can_continue))
        } else {
            self.after_turn_end(step, reason, (can_continue, false))
        }
    }

    fn after_turn_end(
        &mut self,
        step: &mut Step,
        reason: Reason,
        (can_continue, yielded): (bool, bool),
    ) -> Result<(), Fault> {
        if !can_continue && self.lifecycle.is_some() {
            self.lifecycle_stop(step, reason, Consumer::Final { yielded })
        } else {
            self.finish_deep_or_terminal(step, reason, can_continue)?;
            if yielded && let Some(done) = &mut step.done {
                done.yielded = Some(true);
            }
            Ok(())
        }
    }

    pub(super) fn finish_deep_or_terminal(
        &mut self,
        step: &mut Step,
        reason: Reason,
        can_continue: bool,
    ) -> Result<(), Fault> {
        if !self.deep_follow_up(step, &reason, can_continue)? {
            self.finish(step, reason);
        }
        Ok(())
    }

    fn issue_terminal_hook(
        &mut self,
        step: &mut Step,
        reason: Reason,
        (hook, can_continue): (Hook, bool),
    ) -> Result<(), Fault> {
        let id = self.next_id()?;
        step.candidate = Some(self.outcome(reason.clone(), self.text.clone()));
        self.phase = Phase::TerminalGate(Box::new(Gate {
            hook,
            reason,
            previous_history: self.history.len(),
            can_continue,
        }));
        step.effects.push(Effect::TerminalHook { id, hook, can_continue });
        Ok(())
    }

    pub(super) fn update_terminal_candidate(&mut self, reason: Reason, text: &str) -> Result<(), Fault> {
        let Phase::TerminalGate(gate) = &mut self.phase else {
            return Err(Fault::CompletionKind);
        };
        if !matches!(gate.hook, Hook::OnTurnEnd) {
            return Err(Fault::CompletionKind);
        }
        gate.reason = reason;
        self.text = text.to_owned().into();
        Ok(())
    }

    pub(super) fn ending_turn(&self) -> bool {
        matches!(&self.phase, Phase::TerminalGate(gate) if matches!(gate.hook, Hook::OnTurnEnd))
    }

    pub(super) fn terminal_decision(&mut self, step: &mut Step, decision: Option<Decision>) -> Result<(), Fault> {
        let Phase::TerminalGate(gate) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        let Gate {
            hook,
            reason,
            previous_history,
            can_continue,
        } = *gate;
        if matches!(reason, Reason::Aborted) {
            self.finish(step, reason);
            return Ok(());
        }
        let user_selected = decision.is_some();
        if matches!(decision, Some(Decision::Yield)) {
            if matches!(hook, Hook::OnTurnEnd) && self.lifecycle.is_some() {
                return self.after_turn_end(step, reason, (can_continue, true));
            }
            self.finish(step, reason);
            if let Some(outcome) = &mut step.done {
                outcome.yielded = Some(true);
            }
            return Ok(());
        }
        if let (true, Some(Decision::Continue { messages })) = (can_continue, decision) {
            let Some(staged) = app_messages(messages) else {
                let failure = super::ModelFailure::invalid_continuation();
                self.finish(step, Reason::Error { failure });
                return Ok(());
            };
            step.history
                .extend(staged.iter().cloned().map(|message| HistoryEvent::User { message }));
            self.history.extend(staged);
        }
        let had_context = self.history.len() > previous_history || self.injected.extending();
        if can_continue && had_context {
            return self.next_model(step);
        }
        match hook {
            Hook::BeforeCompletion if user_selected => self.end_turn(step, reason, can_continue),
            Hook::BeforeCompletion => self.after_before_completion(step, reason, can_continue),
            Hook::OnTurnEnd => self.after_turn_end(step, reason, (can_continue, false)),
        }
    }
}

fn app_messages(messages: Value) -> Option<Vec<std::sync::Arc<Message>>> {
    let messages: Vec<std::sync::Arc<Message>> = serde_json::from_value(messages).ok()?;
    messages
        .into_iter()
        .map(|message| {
            let source = message
                .extra
                .get("source")
                .and_then(|source| source.get("kind"))
                .and_then(Value::as_str);
            if message.role != "user" || source != Some("app") {
                return None;
            }
            Some(message)
        })
        .collect()
}
