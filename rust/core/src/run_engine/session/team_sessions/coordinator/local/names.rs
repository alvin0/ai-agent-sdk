//! The names of the workers in a team.
use super::super::{Coordinator, ManagedFault};
use crate::run_engine::{Fault, session::managed_queue::Fault as RosterFault, wire::WireFault};

impl Coordinator {
    fn occupied(&self, name: &str) -> bool {
        self.lead_name == name || self.members.lookup(name).is_some()
    }

    /// The other fields of a request are checked before its name.
    pub(in crate::run_engine::session::team_sessions::coordinator) fn check_free(
        &self,
        name: &str,
    ) -> Result<(), ManagedFault> {
        if self.occupied(name) {
            return Err(RosterFault::Duplicate(name.into()).into());
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions::coordinator) fn worker_name(
        &mut self,
        requested: Option<&str>,
        reserved: impl Fn(&str) -> bool,
    ) -> Result<String, ManagedFault> {
        if let Some(name) = requested {
            return Ok(name.into());
        }
        loop {
            self.next_address = self
                .next_address
                .checked_add(1)
                .ok_or(WireFault::Run(Fault::IdExhausted))?;
            let candidate = format!("worker_{}", self.next_address);
            if !self.occupied(&candidate) && !reserved(&candidate) {
                return Ok(candidate);
            }
        }
    }
}
