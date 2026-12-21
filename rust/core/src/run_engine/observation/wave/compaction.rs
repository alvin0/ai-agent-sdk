//! Capture only selected compaction plans around the summary provider lease.
use super::{
    Action, Data, Fault, Hook, Name, Observation, Operation, PendingCapture, SpanHandle, Stamp, Status, Transition,
    Wave, fields,
};
use crate::run_engine::{CompactionTrigger, Effect, Step};
use serde_json::{Map, json};

pub(super) enum TransitionKind {
    OpenHook,
    Close(SpanHandle, Status),
}

impl Wave {
    pub(super) fn apply_maintenance(
        &mut self,
        transition: TransitionKind,
        (observer, root): (&mut Observation, SpanHandle),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        match transition {
            TransitionKind::OpenHook => {
                let (span, action) = self.open_hook(observer, (root, Hook::BeforeStep), stamp)?;
                self.maintenance_hook = Some(span);
                actions.push(action);
                Ok(())
            }
            TransitionKind::Close(span, status) => {
                observer.close_batch(vec![(span, status, Map::new(), false)], stamp, actions)
            }
        }
    }

    pub(super) fn enqueue_maintenance_hook(&mut self, step: &Step, render: Option<u32>) -> bool {
        if render.is_some()
            && step.effects.iter().any(|effect| {
                matches!(
                    effect,
                    Effect::Maintain {
                        trigger: CompactionTrigger::Pressure,
                        ..
                    }
                )
            })
        {
            if self.maintenance_hook.is_none() {
                self.next.push_back(Transition::Maintenance(TransitionKind::OpenHook));
            }
            return true;
        }
        let Some(span) = self.maintenance_hook.take() else {
            return false;
        };
        if let Some(turn_step) = render.filter(|&turn_step| turn_step > self.rendered_step) {
            self.rendered_step = turn_step;
            self.enqueue_memory_render();
        }
        if let Some(operation) = step.effects.iter().find_map(Operation::from_effect)
            && operation.kind == Hook::BeforeStep
        {
            self.hook = Some((operation, Some(span)));
            return true;
        }
        self.next.push_back(Transition::CloseHook(span, Status::Success));
        step.implicit_before_step
    }

    pub(super) fn close_unsettled_maintenance(&mut self, status: Status) {
        if let Some(span) = self.compaction.take() {
            self.next
                .push_back(Transition::Maintenance(TransitionKind::Close(span, status)));
        }
        if let Some(span) = self.maintenance_hook.take() {
            self.next.push_back(Transition::CloseHook(span, status));
        }
    }

    pub(in crate::run_engine) fn open_compaction(
        &mut self,
        (observer, stamp): (&mut Observation, &Stamp),
        (id, trigger, before): (&str, CompactionTrigger, f64),
    ) -> Result<Vec<Action>, Fault> {
        if self.compaction.is_some() {
            return Err(Fault::InvalidSpanHandle);
        }
        let root = self.root.ok_or(Fault::InvalidSpanHandle)?;
        let (span, action) = observer.open(Name::Compaction, (Some(root), Data::new()), stamp)?;
        self.compaction = Some(span);
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({ "compactionId": id, "trigger": trigger, "estimatedInputTokens": before })),
        });
        Ok(vec![action])
    }

    pub(in crate::run_engine) fn close_compaction(
        &mut self,
        (observer, stamp): (&mut Observation, &Stamp),
        (status, data): (Status, Data),
    ) -> Result<Vec<Action>, Fault> {
        let span = self.compaction.take().ok_or(Fault::InvalidSpanHandle)?;
        let mut actions = Vec::new();
        observer.close_batch(vec![(span, status, data, false)], stamp, &mut actions)?;
        Ok(actions)
    }
}
