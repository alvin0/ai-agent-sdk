//! Publish provider-free terminal recovery through a single optional user effect.
use super::{Active, JsonSession, recovery_facts};
use crate::{
    agent_loop::terminal::Recovery,
    model::{ContentBlock, ExtraFields},
    run_engine::{
        Completion, Effect, EffectId, Event, Fault, HistoryEvent, ModelFailure, Reason, Step, TerminalHook, TextPhase,
        protocol::{AssistantContent, ContentTiming, Pending},
        wire::WireFault,
    },
};
use serde::Serialize;
use serde_json::json;

/// A terminal formatter receives only text and the retained public excerpts from tools.
#[derive(Clone, Debug, Serialize)]
pub struct Context {
    reason: Reason,
    #[serde(flatten)]
    recovery: Recovery,
}

impl Context {
    /// The reason recovery was requested, including a model error when present.
    pub fn reason(&self) -> Result<super::agent::EndReason, super::agent::Error> {
        super::agent::EndReason::from_engine(&self.reason, None)
    }
    /// Text returned before recovery. Empty if no text was returned.
    pub fn text(&self) -> &str {
        &self.recovery.text
    }
    /// Message used when the formatter fails or returns empty text.
    pub fn default_text(&self) -> &str {
        &self.recovery.default_text
    }
    /// Recorded tool names and public result excerpts in recovery order.
    pub fn evidence(&self) -> impl ExactSizeIterator<Item = (&str, &str)> {
        self.recovery.evidence()
    }
}

fn block(text: &str) -> ContentBlock {
    ContentBlock {
        kind: "text".into(),
        fields: ExtraFields::from_iter([("text".into(), json!(text)), ("phase".into(), json!("final-answer"))]),
    }
}

fn source() -> serde_json::Value {
    json!({"kind":"app","producer":"terminal-recovery"})
}

impl Recovery {
    /// Use a fresh caller-supplied identity and optional formatted text. Never appends to the journal.
    pub fn message(self, identity: &str, formatted: Option<&str>) -> crate::model::Message {
        let id = crate::run_engine::message_id::message_id(identity, "terminal-recovery");
        crate::model::Message {
            role: "assistant".into(),
            content: vec![block(&self.finish(formatted))],
            extra: ExtraFields::from_iter([("source".into(), source()), ("id".into(), json!(id))]),
        }
    }
}

pub(super) struct Waiting {
    id: EffectId,
    fallback: Recovery,
    reason: Reason,
    terminal: Step,
}

impl JsonSession {
    pub(super) fn prepare_terminal_history(&mut self, step: &mut Step) -> Result<(), WireFault> {
        self.prepare_terminal_recovery(step)?;
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let kept = super::history::commit_history(&mut self.log, active, step)?;
        if step
            .done
            .as_ref()
            .is_some_and(|outcome| matches!(outcome.reason, Reason::HistoryLimit { .. }))
        {
            self.prepare_terminal_recovery(step)?;
        }
        if !kept
            && let Some(active) = &mut self.active
            && active.pending_recovery.is_none()
        {
            let refused = std::mem::take(step);
            *step = active.run.publish_with_notices(refused).map_err(WireFault::Run)?;
        }
        Ok(())
    }

    pub(super) fn prepare_terminal_recovery(&mut self, step: &mut Step) -> Result<(), WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if !active.run.config.hooks.terminal_recovery
            || !active.run.opened.turn
            || matches!(
                step.host_failure
                    .as_ref()
                    .and_then(|failure| failure.diagnostic.as_ref())
                    .and_then(|cause| cause.code()),
                Some("TOOL_ABORTED" | ModelFailure::HOOK_STOP)
            )
            || active.recovered
            || active.pending_recovery.is_some()
        {
            return Ok(());
        }
        let candidate = step.done.as_ref().or_else(|| {
            matches!(
                step.effects.as_slice(),
                [Effect::TerminalHook {
                    hook: TerminalHook::OnTurnEnd,
                    ..
                }]
            )
            .then_some(step.candidate.as_ref())
            .flatten()
        });
        let Some(candidate) = candidate.filter(|candidate| candidate.yielded != Some(true)) else {
            return Ok(());
        };
        let admission_stop = active.run.token_stop.as_ref().map(token_stop_reason);
        let Some((mut reason, recovery)) = recovery_facts::plan(
            (&self.log, &step.history),
            &active.run.tool_catalog,
            candidate,
            (
                active.run.step_budget_spent(),
                admission_stop,
                active.run.injected.count() > 0,
            ),
        ) else {
            return Ok(());
        };
        if matches!(reason, Reason::HostFailure { .. }) {
            reason = public_host_failure(step);
        }
        hold_terminal(active, step, Context { reason, recovery })
    }
}

/// Ask the formatter of the application before the run ends.
fn hold_terminal(active: &mut super::Active, step: &mut Step, context: Context) -> Result<(), WireFault> {
    let id = active.run.next_id().map_err(WireFault::Run)?;
    let terminal = Step {
        effects: std::mem::take(&mut step.effects),
        done: step.done.take(),
        candidate: step.candidate.take(),
        ..Step::default()
    };
    active.pending_recovery = Some(Box::new(Waiting {
        id,
        fallback: context.recovery.clone(),
        reason: context.reason.clone(),
        terminal,
    }));
    active.run.pending.clear();
    active.run.pending.push(Pending::TerminalRecovery(id));
    step.effects.push(Effect::TerminalRecovery {
        id,
        context: Box::new(context),
    });
    Ok(())
}

fn token_stop_reason(stop: &crate::run_engine::token_budget::Stop) -> Reason {
    use crate::run_engine::{step_budget::Budget, token_budget::Stop};
    match stop {
        Stop::Exhausted => Reason::BudgetExhausted {
            budget: Budget::Tokens,
            forced_final_answer: false,
            trigger: None,
        },
        Stop::Unavailable { model_call_id } => Reason::UsageUnavailable {
            model_call_id: model_call_id.clone(),
        },
    }
}

fn public_host_failure(step: &mut Step) -> Reason {
    let diagnostic = step.host_failure.take().and_then(|error| error.diagnostic);
    let code = diagnostic
        .as_ref()
        .and_then(|cause| cause.code())
        .unwrap_or("TURN_RUNTIME_ERROR");
    let message = diagnostic
        .as_ref()
        .map_or(crate::agent_loop::run_errors::UNKNOWN, |cause| cause.message());
    Reason::Error {
        failure: ModelFailure::local(code, message.to_owned()),
    }
}

impl Active {
    pub(super) fn resume_terminal_recovery(&mut self, reply: Completion) -> Result<Step, WireFault> {
        let Completion::TerminalRecovered { id, formatted } = reply else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        if !self.pending_recovery.as_ref().is_some_and(|waiting| waiting.id == id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let Waiting {
            mut terminal,
            fallback,
            reason,
            ..
        } = *self
            .pending_recovery
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let text = fallback.finish(formatted.as_deref());
        if let Some(outcome) = terminal.done.as_mut() {
            outcome.reason = reason;
            outcome.text = text.clone().into();
        } else if let Some(outcome) = terminal.candidate.as_mut() {
            outcome.reason = reason.clone();
            outcome.text = text.clone().into();
            self.run
                .update_terminal_candidate(reason, &text)
                .map_err(WireFault::Run)?;
        }
        self.recovered = true;
        let message = self.run.message("assistant", vec![block(&text)], source());
        self.run.history.push(message.clone());
        terminal.history.push(HistoryEvent::Assistant {
            message: message.clone(),
            usage: None,
            interrupted: None,
            omitted_images: None,
        });
        if self.run.config.emit_events {
            terminal.events.extend(announced(message, text));
        }
        self.run.pending = terminal.effects.iter().map(Pending::from_effect).collect();
        Ok(terminal)
    }
}

/// The answer comes in one piece: no model streamed it.
fn announced(message: std::sync::Arc<crate::model::Message>, text: String) -> [Event; 2] {
    let id = message.extra.get("id").and_then(serde_json::Value::as_str);
    let body = AssistantContent {
        message_id: id.unwrap_or_default().into(),
        text: text.into(),
        timing: ContentTiming::Standalone,
        tool_call_ids: Vec::new(),
        after_tool_call_ids: Vec::new(),
    };
    [
        Event::AssistantMessage {
            message,
            by_model: false,
        },
        Event::AssistantText {
            body: Box::new(body),
            phase: TextPhase::FinalAnswer,
        },
    ]
}
