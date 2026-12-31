//! Keep a terminal lead response private until the coordinator releases it.
//! A subsequent wake replaces that response. Each sub-run retains its own accounting.
use super::super::synthesis::{Step, WakeId};
use super::{Batch, Cancellation, Dispatch, Error, Member, Pause, Team, batch::Kind};
use crate::run_engine::session::{Stamp, agent::Packet};

#[derive(Default)]
pub(super) struct Lead {
    pub(super) waiting: Option<Dispatch>,
    pub(super) wake: Option<WakeId>,
    pub(super) steering: Option<crate::run_engine::agent::Cancel>,
}

fn terminal(reply: &Dispatch) -> bool {
    reply.member == Member::lead() && reply.packet.as_ref().is_ok_and(|packet| packet.end.is_some())
}

impl Team {
    pub(super) fn join_lead(&mut self, batch: &mut Batch, stamp: &Stamp, aborted: bool) -> Result<(), Error> {
        let position = batch.dispatches.iter().position(terminal);
        let first = position.is_some();
        let Some(mut end) = position
            .map(|index| batch.dispatches.remove(index))
            .or_else(|| self.join.waiting.take())
        else {
            return Ok(());
        };
        if end
            .packet
            .as_ref()
            .ok()
            .and_then(|packet| packet.end.as_ref())
            .is_some_and(|end| end.result.is_err())
        {
            self.join.wake = None;
            batch.finish_lead(end, self.cancel_delegation(stamp, aborted)?);
            return Ok(());
        }
        match self.state.lead_step(self.join.wake.take(), stamp)? {
            Step::WaitForMembers { .. } | Step::WaitForLead => {
                self.join.waiting = Some(end);
                if first {
                    batch.dispatches.push(park_lead());
                }
            }
            Step::Wake { id, .. } => {
                self.join.wake = Some(id);
                end.settled = false;
                batch.dispatches.push(end);
                batch.ready.push(Member::lead());
            }
            Step::Failed { message } => {
                end.packet = Err(Error::host(crate::team::coordination::synthesis_failure(&message)));
                batch.finish_lead(end, self.cancel_delegation(stamp, false)?);
            }
            Step::Closed => {
                end.packet = Err(Error::Cancelled {
                    reason: super::super::DISPOSED.into(),
                });
                batch.dispatches.push(end);
            }
            Step::Finished | Step::Exhausted { .. } => batch.dispatches.push(end),
        }
        Ok(())
    }

    /// Cancel delegated work and resolve targets to their current generations.
    pub(super) fn cancel_delegation(&mut self, stamp: &Stamp, aborted: bool) -> Result<Vec<Member>, Error> {
        let workers = self.state.cancel_lead(stamp, aborted)?;
        Ok(workers.into_iter().map(|id| self.current(id)).collect())
    }
}

impl Batch {
    /// Hold the lead result until all requested worker cancellations have been acknowledged.
    pub(super) fn finish_lead(&mut self, end: Dispatch, workers: Vec<Member>) {
        if workers.is_empty() {
            self.dispatches.push(end);
        } else {
            self.cancellations.push(Cancellation {
                targets: workers,
                kind: Kind::Lead(Box::new(end)),
            });
        }
    }
}

fn park_lead() -> Dispatch {
    Dispatch {
        member: Member::lead(),
        settled: false,
        tools: Vec::new(),
        packet: Ok(Packet {
            hook: None,
            effects: Vec::new(),
            events: Vec::new(),
            model_wait_ms: None,
            estimate_usage: None,
            end: None,
        }),
        pause: Some(Pause {
            steering: None,
            store: None,
            task: None,
            effect: None,
            delay_ms: None,
        }),
    }
}
