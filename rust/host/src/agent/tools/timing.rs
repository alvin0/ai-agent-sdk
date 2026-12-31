//! Keep a single elapsed timer across the effects for a staged call, including a suspended reader.
use super::{Completion, Effect, EffectId, Group, SlotId, ToolDeadline};
use tokio::time::Instant;

pub(super) struct Timer {
    limit: ToolDeadline,
    due: Option<Instant>,
    pub(super) program: Option<super::super::program::Outer>,
}

impl Timer {
    pub(super) fn start(&mut self) -> Instant {
        if let Some(clock) = &self.program
            && let Some(due) = clock.due()
        {
            return due;
        }
        *self.due.get_or_insert_with(|| Instant::now() + self.limit.duration())
    }
}

impl Group {
    pub(in crate::agent) fn watch(&mut self, effect: &Effect) -> Option<(EffectId, SlotId, Instant)> {
        match *effect {
            Effect::PrepareTool { slot, pipeline, .. } => {
                self.timers.remove(&slot);
                if let Some(limit) = pipeline {
                    self.timers.insert(
                        slot,
                        Timer {
                            limit,
                            due: None,
                            program: None,
                        },
                    );
                }
                None
            }
            Effect::ToolPolicy { id, slot, .. }
            | Effect::CheckpointTool { id, slot, .. }
            | Effect::ToolAfter {
                id, slot, cut: false, ..
            } => {
                let timer = self.timers.get_mut(&slot)?;
                Some((id, slot, timer.start()))
            }
            _ => None,
        }
    }

    pub(in crate::agent) fn expired(&mut self, id: EffectId, slot: SlotId, unheard: bool) -> Completion {
        self.timers.remove(&slot);
        // A late review can be reissued as a notification. It still needs the original call.
        if self.prepared.remove(&slot).is_some() {
            self.requests.retire(slot);
        }
        Completion::ToolDeadline { id, unheard }
    }
}
