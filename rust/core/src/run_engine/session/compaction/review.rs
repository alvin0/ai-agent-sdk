//! Typed lifecycle effects for a selected prefix and its committed checkpoint.
use super::{Compacted, CompactionTrigger, Completion, Fault, JsonSession, Summarizing, WireFault, hooks::Hook};
use crate::run_engine::{
    EffectId,
    agent::{Error, HookBatch, HookData, HookInput, ModelRequest, Moment, RequestTemplate, Session},
    lifecycle_hooks::{compact::Action, dispatch::Wave},
};

pub(super) struct Review {
    pub(super) id: EffectId,
    wave: Wave,
    after: bool,
}

impl Review {
    pub(super) fn settle(self, state: &mut JsonSession, value: Completion) -> Result<Action, Error> {
        let Completion::LifecycleAdmission { id, reply } = value else {
            return Err(WireFault::Run(Fault::CompletionKind).into());
        };
        if self.id != id {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        Ok(state.settle_compact_wave(self.wave, reply, self.after)?)
    }
}

impl JsonSession {
    pub(super) fn review(
        &self,
        id: EffectId,
        hook: Hook,
        (session_id, summary): (Option<&str>, Option<String>),
    ) -> Result<(HookBatch, Review), Error> {
        let Hook {
            wave,
            trigger,
            turn,
            step,
        } = hook;
        let after = summary.is_some();
        let payload = match summary {
            Some(text) => HookData::PostCompact {
                trigger,
                summary: Some(text),
            },
            None => HookData::PreCompact { trigger },
        };
        let mut input = HookInput::new(payload);
        input.turn = turn;
        input.step = step;
        if let Some(run) = self.active.as_ref().and_then(|active| active.run.lifecycle.as_ref()) {
            run.identify_compaction(&mut input);
        } else {
            input.conversation_id = session_id.map(str::to_owned);
        }
        let batch = HookBatch::wave(id, wave.clone(), input)?;
        Ok((batch, Review { id, wave, after }))
    }
}

impl Session {
    async fn manual_review<F>(
        &mut self,
        hook: Hook,
        summary: Option<String>,
        fire: impl FnOnce(HookBatch) -> F,
    ) -> Result<Option<String>, Error>
    where
        F: Future<Output = Result<Completion, Error>>,
    {
        let id = EffectId(self.state.next_effect);
        self.state.next_effect = self
            .state
            .next_effect
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        let identity = self.lifecycle_id();
        let (batch, review) = self.state.review(id, hook, (Some(identity), summary))?;
        let result = review.settle(&mut self.state, fire(batch).await?)?;
        match result {
            Action::Proceed(instructions) => Ok(Some(instructions)),
            Action::Block => Ok(None),
            Action::Stop(message) => Err(Error::Hook {
                code: crate::run_engine::ModelFailure::HOOK_STOP.into(),
                message,
            }),
        }
    }

    /// Select a manual summary and apply any PreCompact receipts before building its provider request.
    pub async fn prepare_manual<F>(
        &mut self,
        template: &RequestTemplate,
        (id, stamp): (String, Moment),
        fire: impl FnOnce(HookBatch) -> F,
    ) -> Result<Option<(ModelRequest, Summarizing<'_>)>, Error>
    where
        F: Future<Output = Result<Completion, Error>>,
    {
        self.check_open()?;
        let trigger = CompactionTrigger::Manual;
        let Some(candidate) = self.state.candidate(template, (id, stamp, trigger), None)? else {
            return Ok(None);
        };
        let instructions = if let Some(hook) = self.state.compact_wave(trigger, false) {
            let Some(text) = self.manual_review(hook, None, fire).await? else {
                return Ok(None);
            };
            text
        } else {
            String::new()
        };
        let start = candidate.request.stamp.at.clone();
        let Some((model, _)) = self.state.prepare_candidate(candidate, instructions)? else {
            return Ok(None);
        };
        let pending = self.state.pending_stream(&model, start);
        Ok(Some((model, pending)))
    }

    /// Deliver a committed checkpoint to PostCompact. A stop cannot undo that commit.
    pub async fn finish_manual<F>(&mut self, result: &Compacted, fire: impl FnOnce(HookBatch) -> F) -> Result<(), Error>
    where
        F: Future<Output = Result<Completion, Error>>,
    {
        if let Some(hook) = self.state.compact_wave(result.trigger, true) {
            self.manual_review(hook, Some(result.summary.clone()), fire).await?;
        }
        Ok(())
    }
}
