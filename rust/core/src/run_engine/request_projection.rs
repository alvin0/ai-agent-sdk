//! Reconcile a user hook projection with the transcript retained by this run.
use super::lifecycle_hooks::work::Next;
use super::{AgentRun, Effect, Fault, HistoryEvent, ModelFailure, Phase, Step, StepDecision};
use crate::{
    agent_loop::round::{ProjectionSlot, project_slots},
    model::{ContentBlock, ExtraFields, Message},
};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};

pub(super) struct InitialProjection(Vec<String>);

impl InitialProjection {
    fn capture(messages: &[Arc<Message>]) -> Self {
        Self(ids(messages).into_iter().map(str::to_owned).collect())
    }

    fn reconcile(&self, current: &[Arc<Message>], proposed: &[Arc<Message>]) -> Result<Vec<Arc<Message>>, Fault> {
        let original: HashSet<_> = self.0.iter().map(String::as_str).collect();
        let current_ids = ids(current);
        let proposed_ids = ids(proposed);
        let plan = project_slots(&original, &current_ids, &proposed_ids, |slot| {
            let message = proposed.get(slot).ok_or(Fault::CompletionKind)?;
            Ok::<bool, Fault>(
                message
                    .extra
                    .get("source")
                    .and_then(|source| source.get("kind"))
                    .and_then(Value::as_str)
                    == Some("app"),
            )
        })?;
        let messages = plan
            .iter()
            .map(|slot| {
                match *slot {
                    ProjectionSlot::Current(index) => current.get(index),
                    ProjectionSlot::Proposed(index) => proposed.get(index),
                }
                .ok_or(Fault::CompletionKind)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(super::history_pairing::normalize(&messages)
            .map_err(|_| Fault::InvalidModelOutput)?
            .into_iter()
            .map(std::borrow::Cow::into_owned)
            .collect())
    }
}

/// A proposed message without an id is a new message.
fn ids(messages: &[Arc<Message>]) -> Vec<&str> {
    messages
        .iter()
        .map(|item| item.extra.get("id").and_then(Value::as_str).unwrap_or_default())
        .collect()
}

impl AgentRun {
    pub(super) fn begin_work_step(&mut self, step: &mut Step) -> Result<(), Fault> {
        // The hook of the application comes before the review of a prompt, except of one that continues the turn.
        let resumes = self.budget.follows_tools || self.injected.open;
        if resumes && self.config.hooks.needs_before_step() {
            return self.dispatch_before_step(step);
        }
        self.inspect_lifecycle_prompts(step, Next::Begin)
    }

    pub(super) fn dispatch_before_step(&mut self, step: &mut Step) -> Result<(), Fault> {
        if self.announce_reminder(step)? {
            return Ok(());
        }
        if !self.config.hooks.needs_before_step() {
            if self.stop_before_request() {
                return Ok(());
            }
            self.commit_lifecycle_context(step)?;
        }
        if self.config.hooks.needs_before_step() {
            let messages = self.project_model_messages(vec![])?;
            self.phase = Phase::BeforeStep(InitialProjection::capture(&messages));
            step.effects.push(Effect::BeforeStep {
                projection: None,
                id: self.next_id()?,
                turn: self.config.turn,
                step: self.steps,
                work_step: self.work_steps,
                stage: self.model_stage,
                messages,
            });
            return Ok(());
        }
        if self.session_operations {
            self.tallies.hooks.record(super::report::Status::Success);
            step.implicit_before_step = true;
        }
        let projection = if self.history_needs_pairing {
            let visible = self.history.iter().collect::<Vec<_>>();
            let normalized = super::history_pairing::normalize(&visible).map_err(|_| Fault::InvalidModelOutput)?;
            // Pairing only removes rows or inserts synthetic owned rows.
            if normalized.len() == visible.len()
                && normalized
                    .iter()
                    .all(|row| matches!(row, std::borrow::Cow::Borrowed(_)))
            {
                self.history.clone()
            } else {
                normalized.into_iter().map(std::borrow::Cow::into_owned).collect()
            }
        } else {
            self.history.clone()
        };
        self.issue_model(step, projection.with_prompt(self.memory_prompt.as_ref()))
    }

    pub(super) fn before_step(&mut self, step: &mut Step, decision: Option<StepDecision>) -> Result<(), Fault> {
        let Phase::BeforeStep(initial) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        self.inspect_lifecycle_prompts(step, Next::Project { initial, decision })
    }

    pub(super) fn finish_before_step(
        &mut self,
        step: &mut Step,
        initial: InitialProjection,
        decision: Option<StepDecision>,
    ) -> Result<(), Fault> {
        let mut messages = match decision {
            Some(StepDecision::Proceed {
                prepend,
                messages: Some(proposed),
            }) => {
                // The hook replaced the messages, so the memory is not added.
                let mut prepend = prepend.resolve(false)?;
                let current = self.project_model_messages(vec![])?;
                prepend.extend(initial.reconcile(&current, &proposed)?);
                prepend
            }
            Some(StepDecision::Proceed {
                prepend,
                messages: None,
            }) => self.project_model_messages(prepend.resolve(self.memory_prompt.is_some())?)?,
            Some(StepDecision::Reject { reason }) => {
                return self.reject_model_request(step, ModelFailure::step_rejected(reason));
            }
            None => self.project_model_messages(vec![])?,
        };
        messages.extend(self.commit_lifecycle_context(step)?);
        self.issue_model(step, messages.into())
    }

    /// All that lifecycle hooks add goes into one message.
    pub(super) fn commit_lifecycle_context(&mut self, step: &mut Step) -> Result<Option<Arc<Message>>, Fault> {
        let context = self.take_lifecycle_context(step)?;
        if context.is_empty() {
            return Ok(None);
        }
        let text = context.join("\n\n");
        let block = ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([("text".into(), Value::String(text))]),
        };
        let source = json!({"kind": "app", "producer": "lifecycle-hooks"});
        let message = self.message("user", vec![block], source);
        step.history.push(HistoryEvent::User {
            message: message.clone(),
        });
        self.history.push(message.clone());
        Ok(Some(message))
    }

    fn project_model_messages(&self, mut prepend: Vec<Arc<Message>>) -> Result<Vec<Arc<Message>>, Fault> {
        prepend.splice(..0, self.memory_prompt.iter().cloned());
        if self.history_needs_pairing {
            let visible = self.history.iter().collect::<Vec<_>>();
            prepend.extend(
                super::history_pairing::normalize(&visible)
                    .map_err(|_| Fault::InvalidModelOutput)?
                    .into_iter()
                    .map(std::borrow::Cow::into_owned),
            );
        } else {
            prepend.extend(self.history.iter().cloned());
        }
        Ok(prepend)
    }
}

impl AgentRun {
    pub(super) fn next_request(&mut self, step: &mut Step, advance_work: bool) -> Result<(), Fault> {
        if !self.answers_only() {
            if let Some(notice) = self.pending_token_reminder.take() {
                self.append_advice(step, "tool-loop-token-guard", &notice);
            }
            self.step_budget_notice(step, !advance_work);
        }
        // The end of a step with tools takes the input. It comes before what the sections add.
        self.budget.follows_tools = std::mem::take(&mut self.budget.used_tools);
        self.injected.open &= !self.budget.follows_tools;
        if self.budget.follows_tools && self.context.is_some() {
            self.project_injected(step);
        }
        self.forget_answered_tools();
        self.leave_input(step, advance_work)
    }

    pub(super) fn begin_request(&mut self, step: &mut Step, advance_work: bool) -> Result<(), Fault> {
        self.steps = self.steps.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.work_steps = self
            .work_steps
            .checked_add(u32::from(advance_work))
            .ok_or(Fault::IdExhausted)?;
        self.render_memory();
        self.resolve_context(step)
    }

    /// Each request reads the memory again, as a message of its own.
    pub(super) fn render_memory(&mut self) {
        if let Some(prompt) = &mut self.memory_prompt {
            let id = super::trace::message_id(
                b"agent-sdk task memory\0",
                self.config.trace_id.as_bytes(),
                u64::from(self.steps),
            );
            Arc::make_mut(prompt)
                .extra
                .insert("id".into(), serde_json::Value::String(id));
        }
    }
}
