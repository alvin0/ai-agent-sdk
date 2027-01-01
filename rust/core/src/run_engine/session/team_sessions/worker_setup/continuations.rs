//! The original tool slot remains parked until its real factory effects are configured.
use super::super::{ManagedFault, MemberId, TeamRun, batch_tool::Batch, controls, waits::Request};
use super::{barriers::Caller, captures::Captures};
use crate::run_engine::{EffectId, Fault, ToolOutcome, session::Stamp, wire::WireFault};
use std::collections::BTreeMap;

pub(in crate::run_engine::session::team_sessions) enum Continuation {
    Single {
        worker: MemberId,
        admitted: Box<ToolOutcome>,
        legacy: bool,
    },
    Push(Box<Batch>),
    Join {
        batch: Box<Batch>,
        budget_ms: Option<u32>,
    },
}

#[derive(Default)]
pub(in crate::run_engine::session::team_sessions) struct Preparing {
    barriers: super::barriers::Barriers<Pending>,
    captures: Captures,
}

pub(in crate::run_engine::session::team_sessions) struct Pending {
    pub(in crate::run_engine::session::team_sessions) continuation: Continuation,
    attempts: BTreeMap<MemberId, Attempt>,
}

pub(in crate::run_engine::session::team_sessions) enum Attempt {
    Admitted,
    Failed {
        message: String,
        deadline: Option<crate::run_engine::tool_deadline::BodyDeadline>,
    },
    Cancelled,
}

pub(in crate::run_engine::session::team_sessions) enum Released {
    Complete(Box<ToolOutcome>),
    Join(Request),
}

impl Preparing {
    pub(in crate::run_engine::session::team_sessions) fn park(
        &mut self,
        caller: Caller,
        ready: Vec<MemberId>,
        continuation: Continuation,
    ) -> Result<Option<Pending>, ManagedFault> {
        self.barriers
            .park(
                caller,
                ready,
                Pending {
                    continuation,
                    attempts: BTreeMap::new(),
                },
            )
            .map_err(|_| WireFault::Run(Fault::CompletionOrder).into())
    }

    pub(in crate::run_engine::session::team_sessions) fn commissioned(
        &self,
        member: MemberId,
    ) -> impl Iterator<Item = MemberId> + '_ {
        self.barriers.commissioned(member)
    }

    pub(in crate::run_engine::session::team_sessions) fn finish(
        &mut self,
        worker: MemberId,
        attempt: Attempt,
    ) -> Option<(Caller, Pending)> {
        self.barriers.finish(worker, |pending| {
            pending.attempts.insert(worker, attempt);
        })
    }

    pub(in crate::run_engine::session::team_sessions) fn cancel(
        &mut self,
        caller: Caller,
    ) -> Option<(std::collections::BTreeSet<MemberId>, Pending)> {
        self.barriers.cancel(caller)
    }

    pub(in crate::run_engine::session::team_sessions) const fn captures(&mut self) -> &mut Captures {
        &mut self.captures
    }

    pub(in crate::run_engine::session::team_sessions) fn holds_lead_report(
        &self,
        id: crate::team::settlement_queue::SettlementId,
    ) -> bool {
        self.captures.holds_lead_report(id)
    }

    pub(in crate::run_engine::session::team_sessions) fn waiting(&self, caller: Caller) -> Option<Vec<MemberId>> {
        self.barriers.waiting(caller).map(Iterator::collect)
    }
}

impl Pending {
    pub(in crate::run_engine::session::team_sessions) fn cancel(
        self,
        team: &mut TeamRun,
        member: MemberId,
        (captures, stamp, pending): (
            Option<super::super::wait_receipts::Receipts>,
            &Stamp,
            std::collections::BTreeSet<MemberId>,
        ),
    ) -> Result<ToolOutcome, ManagedFault> {
        use super::super::wait_receipts::Receipts;

        let Self { continuation, attempts } = self;
        let mut batch = match continuation {
            Continuation::Single { .. } => {
                team.close_unstarted_setups(pending, stamp)?;
                return Ok(controls::failure("TOOL_ABORTED", "worker setup cancelled".into()));
            }
            Continuation::Push(batch) | Continuation::Join { batch, .. } => batch,
        };
        batch.apply_setup(attempts);
        let receipts = captures.unwrap_or_else(|| Receipts::new([]));
        team.cancel_batch(member, *batch, (receipts, stamp))
    }

    pub(in crate::run_engine::session::team_sessions) fn release(
        self,
        team: &mut TeamRun,
        (caller, effect): (MemberId, EffectId),
        (stamp, captures): (&Stamp, Option<super::super::wait_receipts::Receipts>),
    ) -> Result<Released, ManagedFault> {
        let Self { continuation, attempts } = self;
        let release = match continuation {
            Continuation::Single {
                worker,
                admitted,
                legacy,
            } => {
                let result = match attempts.get(&worker) {
                    Some(Attempt::Admitted) if legacy => controls::indented(team.setup_worker_view(worker)?)?,
                    Some(Attempt::Admitted) => include_setup_guidance(team, *admitted)?,
                    Some(Attempt::Failed {
                        deadline: Some(limit), ..
                    }) => limit.result(),
                    Some(Attempt::Failed { message, .. }) => controls::failure("TOOL_FAILED", message.clone()),
                    Some(Attempt::Cancelled) => controls::failure("TOOL_ABORTED", "worker setup cancelled".into()),
                    None => return Err(WireFault::Run(Fault::CompletionOrder).into()),
                };
                Released::Complete(Box::new(result))
            }
            Continuation::Push(mut batch) => {
                batch.set_guidance(team.take_setup_guidance()?);
                batch.apply_setup(attempts);
                let result = team.finish_batch(caller, *batch, None)?;
                Released::Complete(Box::new(result))
            }
            Continuation::Join { mut batch, budget_ms } => {
                batch.set_guidance(team.take_setup_guidance()?);
                batch.apply_setup(attempts);
                let receipts = captures.ok_or(WireFault::Run(Fault::CompletionOrder))?;
                Released::Join(Request {
                    targets: batch.targets(),
                    receipts: Some(receipts),
                    effect,
                    expires_at: budget_ms.map(|duration| stamp.monotonic_ms + f64::from(duration)),
                    compatibility: None,
                    batch: Some(batch),
                })
            }
        };
        Ok(release)
    }
}

fn include_setup_guidance(team: &mut TeamRun, mut admitted: ToolOutcome) -> Result<ToolOutcome, ManagedFault> {
    let Some(guidance) = team.take_setup_guidance()? else {
        return Ok(admitted);
    };
    let Some(serde_json::Value::Object(mut value)) = admitted.value.take() else {
        return Err(WireFault::Run(Fault::CompletionKind).into());
    };
    value.insert("guidance".into(), serde_json::json!(guidance));
    controls::rendered(serde_json::Value::Object(value))
}

pub(in crate::run_engine::session::team_sessions) struct Spawn {
    pub(in crate::run_engine::session::team_sessions) effect: EffectId,
    pub(in crate::run_engine::session::team_sessions) ready: Vec<MemberId>,
    pub(in crate::run_engine::session::team_sessions) continuation: Continuation,
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn register_worker_setup(
        &mut self,
        owner: Caller,
        spawn: Spawn,
    ) -> Result<(), ManagedFault> {
        let Spawn {
            ready, continuation, ..
        } = spawn;
        let captures = match &continuation {
            Continuation::Join { batch, .. } => {
                let targets = batch.targets();
                let receipts = self.model_wait_receipts(&targets)?;
                Some((targets, receipts))
            }
            Continuation::Single { .. } | Continuation::Push(_) => None,
        };
        if ready.is_empty() {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        self.preparing.park(owner, ready.clone(), continuation)?;
        if let Some((targets, receipts)) = captures
            && self.preparing.captures().reserve(owner, targets, receipts).is_none()
        {
            self.preparing.cancel(owner);
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        self.prepare_setups.extend(ready);
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn abort_preparation(
        &mut self,
        (member, effect): (MemberId, EffectId),
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        let owner = Caller::Managed(member, effect);
        if let Some((pending, plan)) = self.preparing.cancel(owner) {
            if let Continuation::Join { batch, .. } = &plan.continuation {
                self.join_workers(&batch.targets(), false);
            }
            let captured = self.preparing.captures().release(owner);
            self.release_wait_reports(member, captured);
            self.close_unstarted_setups(pending, stamp)?;
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn setup_finished(
        &mut self,
        worker: MemberId,
        attempt: Attempt,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        // The replacement joins before the old worker's close is visible.
        if matches!(attempt, Attempt::Admitted) {
            self.retire_overflow(stamp)?;
        }
        let Some((owner, plan)) = self.preparing.finish(worker, attempt) else {
            return Ok(());
        };
        let captures = self.preparing.captures().release(owner);
        let (Caller::Managed(member, effect) | Caller::Public(member, effect)) = owner;
        let released = plan.release(self, (member, effect), (stamp, captures))?;
        self.release_call(owner, released, stamp);
        Ok(())
    }

    /// Give a parked call of a tool its result.
    pub(in crate::run_engine::session::team_sessions) fn release_call(
        &mut self,
        caller: Caller,
        released: Released,
        stamp: &Stamp,
    ) {
        match caller {
            Caller::Managed(member, effect) => {
                self.setup_wakes.push_back((member, effect, released, stamp.clone()));
            }
            Caller::Public(member, effect) => {
                self.direct_setup_wakes.insert((member, effect), released);
            }
        }
    }
}
