//! Inspect human input at the work boundary while the transcript remains in Rust.
use super::{
    Event as HookEvent,
    admission::{Admission, Delivery, Fault as AdmissionFault, Request},
    dispatch::{Registry, Reply, Wave},
    prompts::{Inspections, StoredPrompt},
};
use crate::{
    model::{ContentBlock, ExtraFields},
    run_engine::{
        AgentRun, Effect, Event, Fault, HistoryEvent, ModelFailure, Phase, Reason, Step, StepDecision,
        protocol::HistoryTarget, request_projection::InitialProjection, trace::message_id,
    },
};
use serde_json::{Value, json};
use std::{collections::VecDeque, sync::Arc};

pub(in crate::run_engine) struct Run {
    pub(in crate::run_engine) worker: Option<super::session::Worker>,
    pub(in crate::run_engine) registry: Arc<Registry>,
    pub(in crate::run_engine) inspected: Inspections,
    pub(super) run_id: String,
    pub(super) conversation_id: String,
    pub(super) stop_continuations: u8,
    pub(super) worker_stop_step: Option<u32>,
    pub(super) notices: VecDeque<super::notice::Notice>,
    pub(super) compact: Vec<(Delivery, Option<String>)>,
    pub(super) result_wave: Option<Wave>,
}

pub(in crate::run_engine) enum Next {
    Begin,
    Dispatch,
    Project {
        initial: InitialProjection,
        decision: Option<StepDecision>,
    },
}

pub(in crate::run_engine) struct Pending {
    next: Next,
    row: StoredPrompt,
    waiting: VecDeque<StoredPrompt>,
    wave: Wave,
}

impl Run {
    pub(in crate::run_engine) fn new(
        registry: Arc<Registry>,
        inspected: Inspections,
        (run_id, conversation_id): (&str, &str),
    ) -> Self {
        Self {
            worker: None,
            registry,
            inspected,
            run_id: run_id.into(),
            conversation_id: conversation_id.into(),
            stop_continuations: 0,
            worker_stop_step: None,
            notices: VecDeque::new(),
            compact: Vec::new(),
            result_wave: None,
        }
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn inspect_lifecycle_prompts(
        &mut self,
        step: &mut Step,
        next: Next,
    ) -> Result<(), Fault> {
        let waiting = self.lifecycle.as_ref().and_then(|run| {
            let wave = run.registry.wave(HookEvent::UserPromptSubmit, None)?;
            Some((wave, run.inspected.pending(&self.history)))
        });
        if let Some((wave, waiting)) = waiting {
            return self.begin_prompt_wave(step, next, (wave, waiting));
        }
        self.after_prompt_wave(step, next)
    }

    fn begin_prompt_wave(
        &mut self,
        step: &mut Step,
        next: Next,
        (wave, mut waiting): (Wave, VecDeque<StoredPrompt>),
    ) -> Result<(), Fault> {
        let Some(row) = waiting.pop_front() else {
            return self.after_prompt_wave(step, next);
        };
        let id = self.next_id()?;
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        step.effects.push(Effect::LifecycleAdmission {
            agent_id: run.worker.as_ref().map(|w| w.agent_id.clone()),
            agent_type: run.worker.as_ref().map(|w| w.agent_type.clone()),
            id,
            request: Box::new(Request::for_prompt(wave.clone(), &row.message)),
            run_id: run.run_id.clone(),
            conversation_id: run.conversation_id.clone(),
            turn: Some(self.config.turn),
            step: Some(self.steps),
        });
        self.phase = Phase::InspectPrompt(Box::new(Pending {
            next,
            row,
            waiting,
            wave,
        }));
        Ok(())
    }

    fn after_prompt_wave(&mut self, step: &mut Step, next: Next) -> Result<(), Fault> {
        match next {
            Next::Begin | Next::Dispatch => self.dispatch_before_step(step),
            Next::Project { initial, decision } => self.finish_before_step(step, initial, decision),
        }
    }

    pub(in crate::run_engine) fn finish_prompt_wave(&mut self, step: &mut Step, reply: Reply) -> Result<(), Fault> {
        let Phase::InspectPrompt(pending) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        let Pending {
            next,
            mut row,
            waiting,
            wave,
        } = *pending;
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        let (mut result, _) = run
            .registry
            .settle(wave.clone(), reply)
            .map_err(|_| Fault::CompletionKind)?;
        let rewritten = Admission::rewrite_prompt(Some(Arc::make_mut(&mut row.message)), &mut result);
        let mut delivery = Delivery::default();
        delivery.conversation_id.clone_from(&run.conversation_id);
        let run_id = run.run_id.clone();
        delivery.append(HookEvent::UserPromptSubmit, result);
        let position = (Some(self.config.turn), Some(self.steps));
        step.events.extend(accept_delivery(self, delivery, &run_id, position));
        match rewritten {
            Ok(true) => self.apply_prompt_rewrite(step, &mut row, &run_id)?,
            Ok(false) => {}
            Err(AdmissionFault::PromptBlocked(message)) => {
                let failure = ModelFailure::local("LIFECYCLE_HOOK_STOP", message);
                self.finish(step, Reason::Error { failure });
                return Ok(());
            }
            Err(AdmissionFault::Lifecycle(_) | AdmissionFault::Registry(_) | AdmissionFault::ReceiptOrder) => {
                return Err(Fault::CompletionKind);
            }
        }
        let run = self.lifecycle.as_mut().ok_or(Fault::CompletionOrder)?;
        run.inspected.checked(&row);
        if waiting.is_empty() {
            let next = if matches!(next, Next::Begin) && !self.config.hooks.needs_before_step() {
                Next::Dispatch
            } else {
                next
            };
            return self.inspect_lifecycle_prompts(step, next);
        }
        self.begin_prompt_wave(step, next, (wave, waiting))
    }

    fn apply_prompt_rewrite(&mut self, step: &mut Step, row: &mut StoredPrompt, run_id: &str) -> Result<(), Fault> {
        let index = self
            .history
            .get(row.row)
            .filter(|record| row.matches(record))
            .map(|_| row.row)
            .or_else(|| self.history.iter().position(|record| row.matches(record)))
            .ok_or(Fault::CompletionOrder)?;
        let revision = self.next_id()?;
        let id = message_id(
            b"agent-sdk lifecycle prompt rewrite\0",
            run_id.as_bytes(),
            u64::from(revision.0),
        );
        let message = super::prompts::rewritten_prompt(row.message.clone(), id);
        step.replacements.push((
            step.history.len(),
            HistoryTarget::VisiblePrompt(row.original_id().into()),
        ));
        step.history.push(HistoryEvent::User {
            message: message.clone(),
        });
        *self.history.get_mut(index).ok_or(Fault::CompletionOrder)? = message.clone();
        row.message = message;
        Ok(())
    }
}

pub(in crate::run_engine) fn accept_delivery(
    run: &mut AgentRun,
    mut delivery: Delivery,
    run_id: &str,
    (turn, step): (Option<u32>, Option<u32>),
) -> Vec<Event> {
    run.hook_operations.record_successes(delivery.successes);
    for _ in &delivery.failures {
        run.hook_operations.record(crate::run_engine::report::Status::Error);
    }
    for text in std::mem::take(&mut delivery.additional_context) {
        let block = ContentBlock {
            kind: "text".into(),
            fields: ExtraFields::from_iter([("text".into(), Value::String(text))]),
        };
        let message = run.message("user", vec![block], json!({"kind":"app","producer":"lifecycle-hooks"}));
        run.lifecycle_context.push(message);
    }
    delivery
        .system_messages
        .into_iter()
        .map(|(event, message)| Event::HookSystemMessage {
            run_id: run_id.into(),
            conversation_id: delivery.conversation_id.clone(),
            hook_event_name: event.name(),
            message,
            turn,
            step,
        })
        .collect()
}

pub(in crate::run_engine) fn accept_start_context(
    run: &mut AgentRun,
    delivery: Option<Delivery>,
    run_id: &str,
) -> Vec<Event> {
    delivery.map_or_else(Vec::new, |delivery| {
        accept_delivery(run, delivery, run_id, (None, None))
    })
}
