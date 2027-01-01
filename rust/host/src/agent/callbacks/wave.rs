//! Keep an interrupted turn hook and its following lifecycle callbacks in the pending operation.
use super::{BatchItem, Handlers, Pending, Requests, Resources, Task, call, deadline};
use crate::{
    Error,
    core::run_engine::{
        Completion, EffectId, SlotId,
        agent::{HookBatch, ToolHooks},
    },
};

pub(in crate::agent) struct AfterBatch {
    id: EffectId,
    turn: Task<Result<(), Error>>,
    wave: Option<Box<HookBatch>>,
    pending: Option<Task<Completion>>,
}

impl Requests {
    pub(super) fn fire(&self, host: &Resources, mut batch: HookBatch) -> Result<Task<Completion>, Error> {
        batch.identify(host.requests.conversation_id(), self.run_id.as_deref());
        host.handlers.fire(batch, self.inbox.as_ref())
    }

    pub(super) fn fire_tool(&self, host: &Resources, slot: SlotId, wave: ToolHooks) -> Result<Task<Completion>, Error> {
        let (review, raw) = self
            .calls
            .get(&slot)
            .ok_or_else(|| Error::host("unknown tool review"))?;
        self.fire(host, wave.batch(review, raw)?)
    }

    pub(super) fn after_batch(
        &mut self,
        host: &Resources,
        id: EffectId,
        (calls, mut wave): (Vec<BatchItem>, Option<Box<HookBatch>>),
    ) -> Result<Pending, Error> {
        let frame = self.take_frame();
        let task = call(&host.handlers.batch, (calls, frame.cancel.clone()))?;
        if let Some(batch) = &mut wave {
            batch.identify(host.requests.conversation_id(), self.run_id.as_deref());
        }
        Ok(Pending::AfterBatch(AfterBatch {
            id,
            turn: deadline::invoke(frame, task),
            wave,
            pending: None,
        }))
    }
}

impl AfterBatch {
    pub(in crate::agent) async fn finish(
        &mut self,
        handlers: &Handlers,
        inbox: Option<&super::super::lifecycle::Inbox>,
    ) -> Result<Completion, Error> {
        if let Some(task) = &mut self.pending {
            return Ok(task.await);
        }
        if let Err(error) = self.turn.as_mut().await {
            return Ok(Completion::hook_failed(self.id, error));
        }
        let Some(batch) = self.wave.take() else {
            return Ok(Completion::HookComplete {
                id: self.id,
                hook: None,
            });
        };
        let task = self.pending.insert(handlers.fire(*batch, inbox)?);
        Ok(task.await)
    }
}
