//! Turn completion callbacks can add app context while work capacity remains.
use super::lifecycle_hooks::stop::Consumer;
use super::observation::hooks::Hook as Operation;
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
    /// A typed continuation that already owns its messages.
    Messages(Vec<std::sync::Arc<Message>>),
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
    /// Whether the turn has a budget for one more request.
    pub(in crate::run_engine) fn can_continue(&self, reason: &Reason) -> bool {
        matches!(reason, Reason::Completed) && !self.step_budget_spent() && self.token_stop.is_none()
    }

    /// Whether the run writes the last answer itself, because the model gave none. A message that
    /// waits does not continue such a run.
    pub(in crate::run_engine) fn recovers_answer(&self) -> bool {
        self.config.hooks.terminal_recovery
            && crate::provider_http::policy::js_trim(&self.text).is_empty()
            && !self
                .history
                .iter()
                .rfind(|message| message.role == "assistant" || super::injected::from_user(message))
                .is_some_and(|message| message.role == "assistant" && super::model_output::has_image(message))
    }

    /// Whether something decides about an answer before the turn ends. A message that waits
    /// continues the run only behind it.
    pub(super) fn has_completion_gate(&self) -> bool {
        self.config.hooks.before_completion
            || self.config.hooks.needs_turn_end()
            || self.lifecycle.is_some()
            || self.deep.is_some()
            || self.injected.team_listens()
    }

    pub(super) fn consider_terminal(&mut self, step: &mut Step, reason: Reason) -> Result<(), Fault> {
        if self.confirmation_window() {
            return self.leave_confirmation(step, reason);
        }
        if self.confirm_after_budget(step, &reason)? {
            return Ok(());
        }
        self.complete_turn(step, reason)
    }

    /// The hooks of the end decide about an answer that nobody has to confirm.
    pub(in crate::run_engine) fn complete_turn(&mut self, step: &mut Step, reason: Reason) -> Result<(), Fault> {
        let can_continue = self.can_continue(&reason);
        if can_continue && self.config.hooks.before_completion {
            self.issue_terminal_hook(step, reason, (Hook::BeforeCompletion, true))
        } else {
            if can_continue && self.lifecycle.is_some() {
                self.imply_hook(Operation::BeforeCompletion);
            }
            self.after_before_completion(step, reason, (can_continue, false))
        }
    }

    fn after_before_completion(
        &mut self,
        step: &mut Step,
        reason: Reason,
        (can_continue, appended): (bool, bool),
    ) -> Result<(), Fault> {
        if !can_continue || self.lifecycle.is_none() {
            self.end_turn(step, reason, can_continue)
        } else if self.answer_stands() {
            if let Some(run) = &mut self.lifecycle {
                run.asked_stop = true;
            }
            self.lifecycle_stop(step, reason, Consumer::BeforeTurnEnd { appended })
        } else if appended {
            self.next_model(step)
        } else {
            self.leave_stop_hooks(step, reason)
        }
    }

    /// A run of the deep mode has an answer only behind its self-check.
    fn answer_stands(&self) -> bool {
        self.deep.as_ref().is_none_or(|run| run.confirmed())
    }

    pub(super) fn leave_stop_hooks(&mut self, step: &mut Step, reason: Reason) -> Result<(), Fault> {
        if self.injected.extending() {
            self.continue_with_input(step)
        } else {
            self.end_turn(step, reason, true)
        }
    }

    /// The input that continues a turn comes before the reminders of the next step.
    pub(super) fn continue_with_input(&mut self, step: &mut Step) -> Result<(), Fault> {
        self.injected.open = false;
        self.project_injected(step);
        self.next_model(step)
    }

    pub(in crate::run_engine) fn end_turn(
        &mut self,
        step: &mut Step,
        reason: Reason,
        can_continue: bool,
    ) -> Result<(), Fault> {
        let can_continue = can_continue && !self.recovers_answer();
        if self.config.hooks.needs_turn_end() {
            self.issue_terminal_hook(step, reason, (Hook::OnTurnEnd, can_continue))
        } else {
            if self.deep.is_some() || self.lifecycle.is_some() {
                self.imply_hook(Operation::OnTurnEnd);
            }
            self.close_turn(step, reason, can_continue)
        }
    }

    pub(super) fn after_turn_end(
        &mut self,
        step: &mut Step,
        reason: Reason,
        (can_continue, yielded): (bool, bool),
    ) -> Result<(), Fault> {
        let asks = self.lifecycle.as_ref().is_some_and(|run| !run.asked_stop);
        if !can_continue && asks && self.answer_stands() {
            self.lifecycle_stop(step, reason, Consumer::Final { yielded })
        } else {
            self.finish_turn(step, reason, (can_continue, yielded))
        }
    }

    pub(super) fn finish_turn(
        &mut self,
        step: &mut Step,
        reason: Reason,
        (can_continue, yielded): (bool, bool),
    ) -> Result<(), Fault> {
        if yielded || !self.follow_up(step, &reason, can_continue)? {
            self.finish_ended(step, reason);
        }
        if let Some(done) = &mut step.done {
            done.ended_turn = true;
            done.yielded = yielded.then_some(true);
        }
        Ok(())
    }

    /// The next turn reads that this one was interrupted. The callbacks of its end did not.
    fn finish_ended(&mut self, step: &mut Step, reason: Reason) {
        if matches!(reason, Reason::Aborted) {
            // Input taken at turn entry or by the team's batch gate belongs to this turn.
            if self.steps == 0 || (self.budget.used_tools && self.injected.team_lead) {
                self.project_injected(step);
            }
            self.record_interruption(step);
        }
        self.finish(step, reason);
    }

    /// Go on with the prompt of the deep mode, or with a message that waits.
    fn follow_up(&mut self, step: &mut Step, reason: &Reason, can_continue: bool) -> Result<bool, Fault> {
        if self.deep_follow_up(step, reason, can_continue)? {
            return Ok(true);
        }
        let continues = can_continue && self.injected.extending();
        if continues {
            self.continue_with_input(step)?;
        }
        Ok(continues)
    }

    /// A message that waited for the end of the cut calls comes in front of the interruption.
    fn project_cut_input(&mut self, step: &mut Step) {
        if self.budget.used_tools {
            self.project_injected(step);
        }
    }

    fn issue_terminal_hook(
        &mut self,
        step: &mut Step,
        reason: Reason,
        (hook, can_continue): (Hook, bool),
    ) -> Result<(), Fault> {
        let id = self.next_id()?;
        if matches!(reason, Reason::Aborted) {
            self.project_cut_input(step);
        }
        step.candidate = Some(self.outcome(reason.clone(), self.text.clone()));
        self.phase = Phase::TerminalGate(Box::new(Gate {
            hook,
            reason,
            previous_history: self.history.len(),
            can_continue,
        }));
        step.effects.push(Effect::TerminalHook {
            id,
            hook,
            can_continue,
            candidate: None,
        });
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

    /// Whether a callback of the turn holds the run. The members of a team hold it at its end like one.
    pub(super) fn awaits_hook(&self) -> bool {
        self.ending_door().is_some()
            || matches!(
                self.phase,
                Phase::BeforeStep(_) | Phase::TerminalGate(_) | Phase::AfterToolBatch(_) | Phase::Maintaining(_)
            )
    }

    pub(super) fn terminal_decision(
        &mut self,
        step: &mut Step,
        decision: Option<Decision>,
        text: Option<String>,
    ) -> Result<(), Fault> {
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
            self.project_cut_input(step);
            self.finish_ended(step, reason);
            return Ok(());
        }
        if let (Hook::OnTurnEnd, Some(text)) = (hook, text) {
            self.text = text.into();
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
        if let (true, Some(choice @ (Decision::Continue { .. } | Decision::Messages(_)))) = (can_continue, decision) {
            let Some(staged) = app_messages(choice) else {
                let failure = super::ModelFailure::invalid_continuation();
                self.finish(step, Reason::Error { failure });
                return Ok(());
            };
            step.history
                .extend(staged.iter().cloned().map(|message| HistoryEvent::User { message }));
            self.history.extend(staged);
        }
        let appended = can_continue && self.history.len() > previous_history;
        match hook {
            Hook::BeforeCompletion if !user_selected && self.lifecycle.is_some() => {
                self.after_before_completion(step, reason, (can_continue, appended))
            }
            _ if appended => self.next_model(step),
            Hook::BeforeCompletion if can_continue && self.injected.extending() => self.continue_with_input(step),
            Hook::BeforeCompletion => self.end_turn(step, reason, can_continue),
            Hook::OnTurnEnd => self.close_turn(step, reason, can_continue),
        }
    }
}

fn app_messages(decision: Decision) -> Option<Vec<std::sync::Arc<Message>>> {
    let messages = match decision {
        Decision::Messages(items) => items,
        Decision::Continue { messages } => serde_json::from_value(messages).ok()?,
        _ => return None,
    };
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
