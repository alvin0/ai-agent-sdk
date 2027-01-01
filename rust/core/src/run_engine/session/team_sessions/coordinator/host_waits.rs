//! Keep public synchronous wait reservations in the team handle.
use super::super::{JsonTeamSessions, TeamRun};
use super::{Coordinator, Fault, ManagedFault, WireFault, decode, encode};
use crate::{interop::WaitGraph, team::coordination::WaitReservation};
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use std::{collections::BTreeMap, num::NonZeroU32};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    sender: String,
    targets: Vec<String>,
}

#[derive(Default)]
pub(super) struct HostWaits {
    graph: Arc<Mutex<WaitGraph>>,
    reservations: BTreeMap<NonZeroU32, WaitReservation>,
    last: u32,
}

impl HostWaits {
    fn ticket(&mut self, wait: WaitReservation) -> Result<NonZeroU32, Fault> {
        let ticket = self
            .last
            .checked_add(1)
            .and_then(NonZeroU32::new)
            .ok_or(Fault::IdExhausted)?;
        self.last = ticket.get();
        self.reservations.insert(ticket, wait);
        Ok(ticket)
    }

    fn finish(&mut self, token: u32) {
        if let Some(token) = NonZeroU32::new(token) {
            self.reservations.remove(&token);
        }
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn reserve_wait(
        &self,
        sender: &str,
        targets: &[String],
    ) -> Result<Option<WaitReservation>, ManagedFault> {
        let owner = self
            .managed
            .as_ref()
            .filter(|owner| !owner.closing)
            .ok_or(WireFault::Run(Fault::Finished))?;
        owner.check_host_wait(sender, targets)?;
        let projected = self.waits.project(owner, &self.direct_controls);
        Ok(WaitReservation::begin(
            &owner.host_waits.graph,
            sender,
            targets.iter().map(String::as_str),
            projected.as_ref(),
        ))
    }
}

impl JsonTeamSessions {
    pub fn begin_host_wait(&mut self, packet: &str) -> Result<String, ManagedFault> {
        let Request { sender, targets } = decode(packet)?;
        let Some(wait) = self.0.reserve_wait(&sender, &targets)? else {
            return Ok(encode(&Option::<NonZeroU32>::None)?);
        };
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let ticket = owner.host_waits.ticket(wait).map_err(WireFault::Run)?;
        Ok(encode(&ticket)?)
    }

    pub fn finish_host_wait(&mut self, token: u32) {
        if let Some(owner) = &mut self.0.managed {
            owner.host_waits.finish(token);
        }
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn held_waits(&self) -> WaitGraph {
        self.host_waits.graph.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(in crate::run_engine::session::team_sessions) fn has_host_waits(&self) -> bool {
        !self
            .host_waits
            .graph
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    fn check_host_wait(&self, sender: &str, targets: &[String]) -> Result<(), ManagedFault> {
        for target in targets {
            let queued = || Ok::<_, ManagedFault>(self.reserved(target));
            if let Some(reason) = crate::team::coordination::wait_error(sender == self.lead_name, queued)? {
                return Err(ManagedFault::Argument {
                    code: "TEAM_QUEUED_WAIT",
                    message: reason.into(),
                });
            }
            if self.address(target).is_none() && self.peers.hosted.lookup(target).is_none() {
                return Err(ManagedFault::Roster {
                    code: "TEAM_UNKNOWN_MEMBER",
                    message: format!("unknown A2A member '{target}'"),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{HostWaits, WaitReservation};
    use crate::run_engine::Fault;

    #[test]
    fn duplicate_release_does_not_remove_another_held_wait() -> Result<(), Fault> {
        let mut waits = HostWaits::default();
        let graph = waits.graph.clone();
        let begin = || WaitReservation::begin(&graph, "lead", ["worker"], None).ok_or(Fault::CompletionOrder);
        let reverse = || WaitReservation::begin(&graph, "worker", ["lead"], None);
        let first = waits.ticket(begin()?)?;
        let second = waits.ticket(begin()?)?;
        waits.finish(first.get());
        waits.finish(first.get());
        assert!(reverse().is_none());
        waits.finish(second.get());
        assert!(reverse().is_some());
        Ok(())
    }
}
