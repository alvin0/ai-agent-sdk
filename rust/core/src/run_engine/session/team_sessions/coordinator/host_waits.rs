//! Keep public synchronous wait reservations in the team handle.
use super::super::JsonTeamSessions;
use super::{Coordinator, Fault, ManagedFault, WireFault, decode, encode};
use crate::{interop::WaitGraph, js_json_utf16::units};
use serde::Deserialize;
use std::{collections::BTreeMap, num::NonZeroU32};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    sender: String,
    targets: Vec<String>,
}

struct Reservation {
    sender: Vec<u16>,
    targets: Vec<Vec<u16>>,
}

#[derive(Default)]
pub(super) struct HostWaits {
    graph: WaitGraph,
    reservations: BTreeMap<NonZeroU32, Reservation>,
    last: u32,
}

impl HostWaits {
    fn begin(&mut self, sender: &str, targets: &[String]) -> Result<Option<NonZeroU32>, Fault> {
        let sender = units(sender);
        let targets = targets.iter().map(|target| units(target)).collect::<Vec<_>>();
        if targets.iter().any(|target| self.graph.would_cycle(&sender, target)) {
            return Ok(None);
        }
        let ticket = self
            .last
            .checked_add(1)
            .and_then(NonZeroU32::new)
            .ok_or(Fault::IdExhausted)?;
        self.last = ticket.get();
        for target in &targets {
            self.graph.hold(&sender, target);
        }
        self.reservations.insert(ticket, Reservation { sender, targets });
        Ok(Some(ticket))
    }

    fn finish(&mut self, token: u32) {
        if let Some(wait) = NonZeroU32::new(token).and_then(|token| self.reservations.remove(&token)) {
            for target in &wait.targets {
                self.graph.release(&wait.sender, target);
            }
        }
    }
}

impl JsonTeamSessions {
    pub fn begin_host_wait(&mut self, packet: &str) -> Result<String, ManagedFault> {
        let Request { sender, targets } = decode(packet)?;
        let owner = self
            .0
            .managed
            .as_mut()
            .filter(|owner| !owner.closing)
            .ok_or(WireFault::Run(Fault::Finished))?;
        owner.check_host_wait(&sender, &targets)?;
        // Public wait reservations share dependencies with parked model
        // controls, even when the latter never leave the Rust scheduler.
        if let Some(member) = owner.address(&sender)
            && self.0.waits.can_reach(
                targets.iter().filter_map(|target| owner.address(target)),
                member,
                &self.0.direct_controls,
            )
        {
            return Ok(encode(&Option::<NonZeroU32>::None)?);
        }
        let ticket = owner.host_waits.begin(&sender, &targets).map_err(WireFault::Run)?;
        Ok(encode(&ticket)?)
    }

    pub fn finish_host_wait(&mut self, token: u32) {
        if let Some(owner) = &mut self.0.managed {
            owner.host_waits.finish(token);
        }
    }
}

impl Coordinator {
    fn check_host_wait(&self, sender: &str, targets: &[String]) -> Result<(), ManagedFault> {
        for target in targets {
            let member = self.address(target);
            if sender != self.lead_name && member.is_some_and(|id| self.timeline.awaits_admission(id)) {
                return Err(ManagedFault::Argument {
                    code: "TEAM_QUEUED_WAIT",
                    message: "cannot peer-wait on a queued worker; return work to the lead".into(),
                });
            }
            if member.is_none() && self.hosted.lookup(target).is_none() {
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
    use super::HostWaits;
    use crate::run_engine::Fault;

    #[test]
    fn duplicate_release_does_not_remove_another_held_wait() -> Result<(), Fault> {
        let mut waits = HostWaits::default();
        let targets = ["worker".into()];
        let first = waits.begin("lead", &targets)?.ok_or(Fault::CompletionOrder)?;
        let second = waits.begin("lead", &targets)?.ok_or(Fault::CompletionOrder)?;
        waits.finish(first.get());
        waits.finish(first.get());
        assert!(waits.begin("worker", &["lead".into()])?.is_none());
        waits.finish(second.get());
        assert!(waits.begin("worker", &["lead".into()])?.is_some());
        Ok(())
    }
}
