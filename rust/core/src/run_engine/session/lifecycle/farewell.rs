//! The hooks hear of the end of a session before the run that they refused is rejected.
use super::{EffectId, Fault, Host, JsonSession, Request, Resume, WireFault, publication, rejection::Refusal};
use crate::run_engine::{
    Completion, Effect,
    lifecycle_hooks::{Event, dispatch::Wave, session::End},
};

pub(super) struct Farewell {
    id: EffectId,
    wave: Wave,
    refusal: Refusal,
}

/// What to do with a refused run.
pub(super) enum Leave {
    /// Tell the hooks first.
    Tell(Effect),
    Reject(Refusal),
}

impl Host {
    pub(super) fn leave(&mut self, refusal: Refusal, id: EffectId) -> Leave {
        let reason = match (&refusal, self.once) {
            (Refusal::Aborted(_), false) => return Leave::Reject(refusal),
            (Refusal::Aborted(_), true) => End::Close,
            _ => End::Error,
        };
        let wave = self.state.end(reason).and_then(|intent| {
            let wave = self.registry.wave(intent.event(), intent.subject())?;
            Some((wave, intent))
        });
        let (Some((wave, intent)), Some(clock)) = (wave, &self.admission) else {
            return Leave::Reject(refusal);
        };
        let (run_id, conversation_id) = clock.identity();
        let effect = Effect::LifecycleAdmission {
            agent_id: self.worker.as_ref().map(|w| w.agent_id.clone()),
            agent_type: self.worker.as_ref().map(|w| w.agent_type.clone()),
            id,
            request: Box::new(Request::for_intent(wave.clone(), intent)),
            run_id: run_id.into(),
            conversation_id: conversation_id.into(),
            turn: None,
            step: None,
        };
        self.farewell = Some(Box::new(Farewell { id, wave, refusal }));
        Leave::Tell(effect)
    }

    fn hear_farewell(&mut self, farewell: Farewell, receipt: Resume) -> Result<Refusal, WireFault> {
        let Farewell { id, wave, refusal } = farewell;
        let [Completion::LifecycleAdmission { id: heard, reply }] =
            <[_; 1]>::try_from(receipt.replies).map_err(|_| WireFault::Run(Fault::CompletionCount))?
        else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        if heard != id {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let (output, _) = self
            .registry
            .settle(wave, reply)
            .map_err(|_| WireFault::Run(Fault::CompletionKind))?;
        if let Some(clock) = self.admission.as_mut() {
            clock.end = receipt.stamp;
            clock.said(Event::SessionEnd, output);
        }
        if let Some(batch) = receipt.background {
            self.inbox.hold(batch, (None, None));
        }
        Ok(refusal)
    }
}

impl JsonSession {
    /// Whether a run waits for a hook before it starts or is refused.
    pub(in crate::run_engine::session) fn admitting(&self) -> bool {
        self.lifecycle_pending.is_some() || self.lifecycle.as_ref().is_some_and(|host| host.farewell.is_some())
    }

    pub(super) fn take_farewell(&mut self) -> Option<Box<Farewell>> {
        self.lifecycle.as_mut()?.farewell.take()
    }

    /// Without a receipt the caller did not wait for the hooks.
    pub(super) fn finish_farewell<T>(
        &mut self,
        farewell: Farewell,
        receipt: Option<Resume>,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let mut host = self.lifecycle.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let refusal = match receipt {
            Some(receipt) => host.hear_farewell(farewell, receipt)?,
            None => farewell.refusal,
        };
        self.publish_rejection(host, refusal, emit)
    }
}
