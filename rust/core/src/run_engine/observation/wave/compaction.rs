//! Capture only selected compaction plans around the summary provider lease.
use super::{
    Action, Data, Fault, Hook, Name, Observation, Operation, PendingCapture, SpanHandle, Stamp, Status, Transition,
    Wave, fields,
};
use crate::run_engine::{
    CompactionTrigger, Effect, Step,
    observation::record::{Ended, Note},
};
use serde_json::{Map, json};
use std::ops::ControlFlow;

pub(super) enum TransitionKind {
    OpenHook(Hook),
    CloseHook,
    Close(SpanHandle, Status),
    Open(Data),
    CloseManual(Ended),
}

/// The hook of the SDK that an automatic compaction runs in.
fn around_compaction(effect: &Effect) -> Option<Hook> {
    match effect {
        Effect::Maintain { trigger, .. } => match trigger {
            CompactionTrigger::Pressure => Some(Hook::BeforeStep),
            CompactionTrigger::ContextOverflow => Some(Hook::RequestError),
            CompactionTrigger::Manual => None,
        },
        _ => None,
    }
}

impl Wave {
    pub(super) fn apply_maintenance(
        &mut self,
        transition: TransitionKind,
        (observer, root): (&mut Observation, SpanHandle),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        match transition {
            TransitionKind::OpenHook(hook) => {
                let (span, action) = self.open_hook(observer, (root, &hook), stamp)?;
                self.maintenance_hook = Some((hook, span));
                actions.push(action);
                Ok(())
            }
            TransitionKind::CloseHook => {
                let (_, span) = self.maintenance_hook.take().ok_or(Fault::InvalidSpanHandle)?;
                observer.close_batch(vec![(span, Status::Success, Map::new(), false)], stamp, actions)
            }
            TransitionKind::Close(span, status) => {
                observer.close_batch(vec![(span, status, Map::new(), false)], stamp, actions)
            }
            TransitionKind::Open(data) => {
                let (span, action) = observer.open(Name::Compaction, (Some(root), Data::new()), stamp)?;
                self.compaction = Some(span);
                self.awaiting.push(PendingCapture { span, data });
                actions.push(action);
                Ok(())
            }
            TransitionKind::CloseManual(ended) => {
                let span = self.compaction.take().ok_or(Fault::InvalidSpanHandle)?;
                observer.close_batch(vec![(span, ended.status, ended.data(), false)], stamp, actions)
            }
        }
    }

    /// A compaction that the application asks for is a run without a turn.
    pub(in crate::run_engine) fn open_manual(&mut self, skills: Ended) {
        let ready = skills.status == Status::Success;
        self.enqueue_skills(skills);
        if ready {
            let data = fields(json!({ "trigger": CompactionTrigger::Manual }));
            self.next.push_back(Transition::Maintenance(TransitionKind::Open(data)));
        }
    }

    pub(in crate::run_engine) fn end_manual(&mut self, compaction: Option<Ended>, (status, data): (Status, Data)) {
        if let Some(ended) = compaction {
            let end = TransitionKind::CloseManual(ended);
            self.next.push_back(Transition::Maintenance(end));
        }
        self.next.push_back(Transition::EndRun { status, data });
    }

    /// A step hook that nobody calls. The memory of the run renders inside it.
    pub(super) fn enqueue_implicit_step(&mut self, render: bool) {
        let open = TransitionKind::OpenHook(Hook::BeforeStep);
        self.next.push_back(Transition::Maintenance(open));
        if render {
            self.enqueue_memory_render();
        }
        self.next.push_back(Transition::Maintenance(TransitionKind::CloseHook));
    }

    /// Returns whether the step still needs a step hook that nobody calls, or a break when
    /// the hook that is open takes the whole step.
    pub(super) fn enqueue_maintenance_hook(
        &mut self,
        step: &Step,
        (render, ended): (Option<u32>, Option<Ended>),
    ) -> ControlFlow<(), bool> {
        if let Some(hook) = render.and_then(|_| step.effects.iter().find_map(around_compaction)) {
            if self.maintenance_hook.is_none() {
                let open = TransitionKind::OpenHook(hook);
                self.next.push_back(Transition::Maintenance(open));
            }
            return ControlFlow::Break(());
        }
        if self.compaction.is_some() {
            return ControlFlow::Continue(step.implicit_before_step);
        }
        let Some((hook, span)) = self.maintenance_hook.take() else {
            return ControlFlow::Continue(step.implicit_before_step);
        };
        let ended = ended.unwrap_or_else(|| Status::Success.into());
        let begins = hook == Hook::BeforeStep;
        // A hook that stops the run leaves no time for the memory.
        if let Some(turn_step) = render.filter(|&turn_step| begins && turn_step > self.rendered_step) {
            self.rendered_step = turn_step;
            if ended.status != Status::Error {
                self.enqueue_memory_render();
            }
        }
        if let Some(operation) = step.effects.iter().find_map(Operation::from_effect)
            && operation.kind == hook
        {
            self.hook = Some((operation, Some(span)));
            return ControlFlow::Break(());
        }
        self.next.push_back(Transition::CloseHook(span, ended));
        ControlFlow::Continue(!begins && step.implicit_before_step)
    }

    pub(super) fn close_unsettled_maintenance(&mut self, status: Status) {
        if let Some(span) = self.compaction.take() {
            self.next
                .push_back(Transition::Maintenance(TransitionKind::Close(span, status)));
        }
        if let Some((_, span)) = self.maintenance_hook.take() {
            self.next.push_back(Transition::CloseHook(span, status.into()));
        }
    }

    pub(in crate::run_engine) fn open_compaction(
        &mut self,
        (observer, stamp): (&mut Observation, &Stamp),
        (hooks, name): (Vec<Note>, String),
    ) -> Result<Vec<Action>, Fault> {
        if self.compaction.is_some() {
            return Err(Fault::InvalidSpanHandle);
        }
        self.enqueue_notes(hooks);
        let data = fields(json!({ "name": name }));
        self.next.push_back(Transition::Maintenance(TransitionKind::Open(data)));
        self.advance(observer, stamp)
    }

    pub(in crate::run_engine) fn close_compaction(
        &mut self,
        (observer, stamp): (&mut Observation, &Stamp),
        ended: Ended,
    ) -> Result<Vec<Action>, Fault> {
        let span = self.compaction.take().ok_or(Fault::InvalidSpanHandle)?;
        let mut actions = Vec::new();
        observer.close_batch(vec![(span, ended.status, ended.data(), false)], stamp, &mut actions)?;
        Ok(actions)
    }
}
