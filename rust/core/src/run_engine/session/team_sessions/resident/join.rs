//! Keep a terminal lead response private until the coordinator releases it.
//! A subsequent wake replaces that response. Each sub-run retains its own accounting.
use super::super::synthesis::{Step, WakeId};
use super::{Batch, Cancellation, Dispatch, Error, Member, Pause, Team, batch::Kind};
use crate::run_engine::session::{Stamp, agent::Packet};

use crate::team::coordination::join::{Answer, Cause};

#[derive(Default)]
pub(super) struct Lead {
    pub(super) waiting: Option<Dispatch>,
    pub(super) previous: Answer<Box<crate::run_engine::agent::Response>>,
    answer: Option<Box<Result<crate::run_engine::agent::Response, Error>>>,
    pub(super) wake: Option<WakeId>,
    pub(super) steering: Option<crate::run_engine::agent::Cancel>,
}

fn terminal(reply: &Dispatch) -> bool {
    reply.member == Member::lead() && reply.packet.as_ref().is_ok_and(|packet| packet.end.is_some())
}

impl Lead {
    // Keep the last successful reply while the lead answers new mail. The
    // interrupted wake still publishes its own terminal event and accounting.
    fn remember(&mut self, end: &Dispatch) {
        if let Some(reply) = end.packet.as_ref().ok().and_then(|p| p.end.as_ref())
            && let Ok(response) = &reply.result
            && (self.previous.pending() || response.outcome.completed)
        {
            self.previous.record(false, Some(Box::new(response.clone())));
        }
    }

    fn publish(&mut self, error: Option<Error>) {
        let stopped = self.previous.stopped();
        let previous = self.previous.take();
        if stopped {
            self.answer = match error {
                Some(error) => Some(Box::new(Err(error))),
                None => previous.map(|reply| Box::new(Ok(*reply))),
            };
        }
    }
}

impl Team {
    /// Take the caller's separate answer when the lead's mailbox deadline interrupted
    /// an automatic wake. Normally the caller gets the terminal packet directly.
    pub fn take_lead_answer(&mut self) -> Option<Result<crate::run_engine::agent::Response, Error>> {
        self.join.answer.take().map(|reply| *reply)
    }

    pub(super) fn join_lead(&mut self, batch: &mut Batch, stamp: &Stamp, aborted: bool) -> Result<(), Error> {
        let position = batch.dispatches.iter().position(terminal);
        let first = position.is_some();
        let Some(mut end) = position
            .map(|index| batch.dispatches.remove(index))
            .or_else(|| self.join.waiting.take())
        else {
            return Ok(());
        };
        let owner = self.state.owns_group();
        let stopped = self.join.previous.stopped();
        let rejected = end
            .packet
            .as_ref()
            .ok()
            .and_then(|p| p.end.as_ref())
            .is_some_and(|end| end.result.is_err());
        if let Some(cause) = Cause::conclude(owner, !stopped && rejected, aborted) {
            self.join.wake = None;
            self.join.publish(None);
            batch.finish_lead(end, self.cancel_delegation(stamp, cause)?);
            return Ok(());
        }
        match self.state.lead_step(self.join.wake.take(), stamp, stopped)? {
            Step::WaitForMembers { .. } | Step::WaitForLead => {
                self.join.waiting = Some(end);
                if first {
                    batch.dispatches.push(park_lead());
                }
            }
            Step::Wake { id, .. } => {
                if self.state.0.managed.as_ref().is_some_and(|owner| owner.timed_wakes()) {
                    self.join.remember(&end);
                }
                self.join.wake = Some(id);
                end.settled = false;
                batch.dispatches.push(end);
                batch.ready.push(Member::lead());
            }
            Step::Failed { message } => self.failed_synthesis(batch, end, (stamp, &message))?,
            Step::Closed => {
                self.join.previous = Answer::default();
                end.packet = Err(Error::Cancelled {
                    reason: super::super::DISPOSED.into(),
                });
                batch.dispatches.push(end);
            }
            Step::Finished | Step::Exhausted { .. } => {
                self.join.publish(None);
                batch.dispatches.push(end);
            }
        }
        Ok(())
    }

    fn failed_synthesis(
        &mut self,
        batch: &mut Batch,
        mut end: Dispatch,
        (stamp, message): (&Stamp, &str),
    ) -> Result<(), Error> {
        let error = Error::host(crate::team::coordination::synthesis_failure(message));
        if !self.join.previous.stopped() {
            end.packet = Err(error.clone());
        }
        self.join.publish(Some(error));
        if let Some(cause) = Cause::conclude(self.state.owns_group(), true, false) {
            batch.finish_lead(end, self.cancel_delegation(stamp, cause)?);
        } else {
            batch.dispatches.push(end);
        }
        Ok(())
    }

    /// Cancel delegated work and resolve targets to their current generations.
    pub(super) fn cancel_delegation(&mut self, stamp: &Stamp, cause: Cause) -> Result<Vec<Member>, Error> {
        let workers = self.state.cancel_lead(stamp, cause)?;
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
