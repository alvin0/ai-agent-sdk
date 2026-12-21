//! Observe the load or commit around the actual caller-owned store effect.
use super::{
    Action, Data, Fault, Name, Observation, PendingCapture, SpanHandle, Stamp, Status, Step, Transition, Wave, fields,
};
use crate::run_engine::{Effect, session::RuntimeMemoryRequest};
use serde_json::{Value, json};

impl Wave {
    pub(super) fn queue_memory_store(&mut self, step: &Step) {
        let operation = step.effects.iter().find_map(|effect| match effect {
            Effect::MemoryStore {
                request: RuntimeMemoryRequest::Load { .. },
                ..
            } => Some("load"),
            Effect::MemoryStore {
                request: RuntimeMemoryRequest::Commit { .. },
                ..
            } => Some("commit"),
            _ => None,
        });
        if let Some(action) = operation {
            self.next.push_back(Transition::OpenMemoryStore(action));
        }
    }

    pub(in crate::run_engine) fn finish_memory_store(&mut self, status: Status, diagnostic: Option<Value>) {
        let data = diagnostic.map_or_else(Data::new, |error| fields(json!({ "error": error })));
        self.next.push_back(Transition::CloseMemoryStore { status, data });
    }

    pub(super) fn open_memory_store(
        &mut self,
        observer: &mut Observation,
        (root, action): (SpanHandle, &'static str),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        if self.memory_store.is_some() {
            return Err(Fault::InvalidSpanHandle);
        }
        let (span, effect) = observer.open(Name::Memory, (Some(root), Data::new()), stamp)?;
        self.memory_store = Some(span);
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({ "action": action })),
        });
        actions.push(effect);
        Ok(())
    }

    pub(super) fn close_memory_store(
        &mut self,
        observer: &mut Observation,
        (status, data): (Status, Data),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let span = self.memory_store.take().ok_or(Fault::InvalidSpanHandle)?;
        observer.close_batch(vec![(span, status, data, false)], stamp, actions)
    }
}
