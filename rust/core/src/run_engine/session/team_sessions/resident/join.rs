//! Keep a terminal lead response private until the coordinator releases it.
//! A subsequent wake replaces that response. Each sub-run retains its own accounting.
use super::super::synthesis::{Step, WakeId};
use super::{Batch, Cancellation, Dispatch, Error, Member, Pause, Team, batch::Kind};
use crate::run_engine::session::{Stamp, agent::Packet};

#[derive(Default)]
pub(super) struct Lead {
    pub(super) waiting: Option<Dispatch>,
    pub(super) wake: Option<WakeId>,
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
            return self.cancel_delegation(end, stamp, aborted, batch);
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
                end.packet = Err(Error::host(format!("Lead synthesis failed: {message}")));
                self.cancel_delegation(end, stamp, false, batch)?;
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

    pub(super) fn cancel_delegation(
        &mut self,
        end: Dispatch,
        stamp: &Stamp,
        aborted: bool,
        batch: &mut Batch,
    ) -> Result<(), Error> {
        let workers = self.state.cancel_lead(stamp, aborted)?;
        if workers.is_empty() {
            batch.dispatches.push(end);
        } else {
            batch.cancellations.push(Cancellation {
                targets: workers.into_iter().map(|id| self.current(id)).collect(),
                kind: Kind::Lead(Box::new(end)),
            });
        }
        Ok(())
    }
}

fn park_lead() -> Dispatch {
    Dispatch {
        member: Member::lead(),
        settled: false,
        tools: Vec::new(),
        packet: Ok(Packet {
            effects: Vec::new(),
            events: Vec::new(),
            model_wait_ms: None,
            end: None,
        }),
        pause: Some(Pause {
            effect: None,
            delay_ms: None,
        }),
    }
}
