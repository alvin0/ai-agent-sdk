//! Inspect human input at the work boundary while the transcript remains in Rust.
use super::{
    Event as HookEvent,
    admission::{Admission, Delivery, Fault as AdmissionFault, Request},
    dispatch::{Background, Registry, Reply, Wave},
    prompts::{Inspections, StoredPrompt},
    session::End,
};
use crate::run_engine::{
    AgentRun, Effect, Event, Fault, HistoryEvent, Phase, Step, StepDecision, observation::hooks::Hook,
    protocol::HistoryTarget, request_projection::InitialProjection, trace::message_id,
};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

pub(in crate::run_engine) struct Run {
    pub(in crate::run_engine) worker: Option<super::session::Worker>,
    pub(in crate::run_engine) registry: Arc<Registry>,
    pub(in crate::run_engine) inspected: Inspections,
    pub(super) run_id: String,
    pub(super) conversation_id: String,
    pub(super) stop_continuations: u8,
    pub(super) worker_stop_step: Option<u32>,
    /// The turn and the step that began last.
    pub(in crate::run_engine) begun: Option<(u32, u32)>,
    /// The run has no session of its own, so its caller ends the lifecycle.
    pub(in crate::run_engine) standalone: bool,
    /// The session closes behind this run.
    pub(in crate::run_engine) once: bool,
    /// Why the session ended with this run.
    pub(in crate::run_engine) closed: Option<End>,
    /// The Stop hooks had their word about the answer of this step.
    pub(in crate::run_engine) asked_stop: bool,
    /// The reminders that the hooks know.
    pub(super) reminded: HashSet<String>,
    pub(super) notices: VecDeque<super::notice::Notice>,
    pub(super) compact: Vec<(Delivery, Option<String>)>,
    pub(super) result_wave: Option<Wave>,
    pub(in crate::run_engine) activations: Option<Box<Delivery>>,
    /// What a hook said that stops the run at the end of the tool batch.
    pub(super) stopped: Option<String>,
    pub(in crate::run_engine) inbox: Inbox,
}

/// The turn and the step, if there are any.
type Place = (Option<u32>, Option<u32>);

/// What hooks said that the next request did not carry yet. It outlives the run.
#[derive(Default)]
pub(in crate::run_engine) struct Inbox {
    pub(in crate::run_engine) context: Vec<String>,
    /// The answers of background hooks, with the place in the run where they came.
    held: Vec<(Held, Place)>,
}

enum Held {
    Local(Background),
    Borrowed(Box<Delivery>),
}

impl Inbox {
    pub(in crate::run_engine) fn borrow(&mut self, delivery: Delivery) {
        self.held.push((Held::Borrowed(Box::new(delivery)), (None, None)));
    }

    pub(in crate::run_engine) fn hold(&mut self, batch: Background, position: Place) {
        self.held.push((Held::Local(batch), position));
    }
}

pub(in crate::run_engine) enum Next {
    Begin,
    Project {
        initial: InitialProjection,
        decision: Option<StepDecision>,
    },
}

#[derive(Clone, Copy)]
enum Inspection {
    BeforeHook,
    AfterHook,
    Projection,
}

pub(in crate::run_engine) struct Pending {
    inspection: Inspection,
    pub(super) next: Next,
    row: StoredPrompt,
    waiting: VecDeque<StoredPrompt>,
    pub(super) wave: Wave,
}

impl Pending {
    pub(in crate::run_engine) const fn projecting(&self) -> bool {
        matches!(self.inspection, Inspection::Projection)
    }
}

impl Run {
    /// The run ends before its first turn. No hook hears of a turn.
    pub(in crate::run_engine) fn leave_unstarted(&mut self) {
        self.begun = None;
        self.notices.clear();
    }

    /// The hook of this event did not run, and what follows it does not either.
    pub(super) fn recall(&mut self, event: super::Event) {
        self.notices.clear();
        match event {
            super::Event::SessionEnd => self.closed = None,
            super::Event::SubagentStop => self.worker_stop_step = None,
            _ => {}
        }
    }

    pub(in crate::run_engine) fn new(
        registry: Arc<Registry>,
        inspected: Inspections,
        inbox: Inbox,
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
            begun: None,
            standalone: false,
            once: false,
            closed: None,
            asked_stop: false,
            reminded: HashSet::new(),
            notices: VecDeque::new(),
            compact: Vec::new(),
            result_wave: None,
            activations: None,
            stopped: None,
            inbox,
        }
    }
}

impl AgentRun {
    /// Keep what background hooks answered until the next request.
    pub(in crate::run_engine) fn hold_background(&mut self, batch: Background) {
        let position = (Some(self.config.turn), Some(self.steps));
        if let Some(run) = self.lifecycle.as_mut() {
            run.inbox.hold(batch, position);
        }
    }

    /// Collect the text that hooks add to the next request.
    pub(in crate::run_engine) fn take_lifecycle_context(&mut self, step: &mut Step) -> Result<Vec<String>, Fault> {
        let Some(run) = self.lifecycle.as_mut() else {
            return Ok(Vec::new());
        };
        let held = std::mem::take(&mut run.inbox.held);
        let (registry, run_id) = (Arc::clone(&run.registry), run.run_id.clone());
        let conversation_id = run.conversation_id.clone();
        for (batch, position) in held {
            let mut delivery = match batch {
                Held::Local(batch) => {
                    let mut delivery = Delivery::default();
                    registry
                        .deliver(batch, &mut delivery)
                        .map_err(|_| Fault::CompletionOrder)?;
                    delivery
                }
                Held::Borrowed(delivery) => *delivery,
            };
            delivery.conversation_id.clone_from(&conversation_id);
            step.events.extend(accept_delivery(self, delivery, &run_id, position));
        }
        Ok(self
            .lifecycle
            .as_mut()
            .map(|run| std::mem::take(&mut run.inbox.context))
            .unwrap_or_default())
    }

    pub(in crate::run_engine) fn inspect_lifecycle_prompts(
        &mut self,
        step: &mut Step,
        next: Next,
    ) -> Result<(), Fault> {
        let inspection = match next {
            Next::Begin => Inspection::BeforeHook,
            Next::Project { .. } => Inspection::AfterHook,
        };
        self.inspect_prompts(step, next, inspection)
    }

    fn inspect_prompts(&mut self, step: &mut Step, next: Next, inspection: Inspection) -> Result<(), Fault> {
        let waiting = self.lifecycle.as_ref().and_then(|run| {
            let wave = run.registry.wave(HookEvent::UserPromptSubmit, None)?;
            let mut waiting = run.inspected.pending(&self.history);
            if self.reviews_once(&next) && self.steps <= 1 {
                let fresh = step.injected.as_ref().map_or(0, ExactSizeIterator::len);
                let known = self.history.len().saturating_sub(fresh);
                waiting.retain(|row| row.row < known);
            }
            Some((wave, waiting))
        });
        if let Some((wave, waiting)) = waiting {
            return self.begin_prompt_wave(step, next, (wave, waiting, inspection));
        }
        self.after_prompt_wave(step, next)
    }

    /// Before the hook of the application the hooks review only the prompts that are there already.
    fn reviews_once(&self, next: &Next) -> bool {
        matches!(next, Next::Begin) && self.config.hooks.needs_before_step()
    }

    fn begin_prompt_wave(
        &mut self,
        step: &mut Step,
        next: Next,
        (wave, mut waiting, inspection): (Wave, VecDeque<StoredPrompt>, Inspection),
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
            inspection,
            next,
            row,
            waiting,
            wave,
        }));
        Ok(())
    }

    fn after_prompt_wave(&mut self, step: &mut Step, next: Next) -> Result<(), Fault> {
        match next {
            Next::Begin => self.dispatch_before_step(step),
            Next::Project { initial, decision } => self.finish_before_step(step, initial, decision),
        }
    }

    pub(in crate::run_engine) fn finish_prompt_wave(&mut self, step: &mut Step, reply: Reply) -> Result<(), Fault> {
        let Phase::InspectPrompt(pending) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        let Pending {
            inspection,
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
                // The hook of the step counts when it starts the request.
                if !matches!(next, Next::Project { .. }) {
                    self.imply_hook(Hook::BeforeStep);
                }
                self.stop_inside_hook(step, message);
                return Ok(());
            }
            Err(AdmissionFault::Lifecycle(_) | AdmissionFault::Registry(_) | AdmissionFault::ReceiptOrder) => {
                return Err(Fault::CompletionKind);
            }
        }
        let run = self.lifecycle.as_mut().ok_or(Fault::CompletionOrder)?;
        run.inspected.checked(&row);
        if waiting.is_empty() {
            // Session steering during request projection belongs to the next request.
            return match inspection {
                Inspection::BeforeHook if self.reviews_once(&next) => self.after_prompt_wave(step, next),
                Inspection::BeforeHook => self.inspect_prompts(step, next, Inspection::AfterHook),
                Inspection::AfterHook => self.inspect_prompts(step, next, Inspection::Projection),
                Inspection::Projection => self.after_prompt_wave(step, next),
            };
        }
        self.begin_prompt_wave(step, next, (wave, waiting, inspection))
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
    run.account_hooks(std::mem::take(&mut delivery.handled));
    if let Some(lifecycle) = run.lifecycle.as_mut() {
        lifecycle.inbox.context.append(&mut delivery.additional_context);
    }
    delivery
        .system_messages
        .into_iter()
        .map(|(event, message)| {
            crate::run_engine::Event::notice(
                (run_id, &delivery.conversation_id),
                run.lifecycle.as_ref().and_then(|state| state.registry.member.get()),
                (event.name(), message),
                (turn, step),
            )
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

impl Event {
    /// Use the identity attached to the hook registry. A worker's task never appears in the message.
    pub(in crate::run_engine) fn notice(
        (run_id, conversation_id): (&str, &str),
        member: Option<&super::dispatch::Member>,
        (hook_event_name, message): (&'static str, String),
        (turn, step): (Option<u32>, Option<u32>),
    ) -> Self {
        Self::HookSystemMessage {
            run_id: run_id.to_owned(),
            conversation_id: conversation_id.to_owned(),
            agent_id: member.map(|m| m.agent_id.clone()),
            agent_type: member.map(|m| m.agent_type.clone()),
            hook_event_name,
            message,
            turn,
            step,
        }
    }
}
