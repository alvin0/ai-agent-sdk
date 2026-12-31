//! Resolve model wait addresses against the retained Rust roster.
use super::{Coordinator, ManagedFault, MemberId, Status, member_id, worker_id};
use crate::{run_engine::wire::WireFault, team::settlement_queue::Report};

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn wait_budget(
        &self,
        input: &super::super::wait_input::Input<'_>,
    ) -> Result<Option<f64>, super::super::wait_input::Invalid> {
        input.budget(
            f64::from(self.delivery.min_wait_timeout_ms),
            self.delivery.wait_timeout_ms.map(f64::from),
        )
    }

    pub(in crate::run_engine::session::team_sessions) fn wait_targets(
        &self,
        caller: MemberId,
        (addresses, compatibility): (Option<&[&str]>, bool),
    ) -> Result<Vec<MemberId>, String> {
        let noun = if compatibility { "A2A member" } else { "worker" };
        match addresses {
            Some(addresses) => addresses
                .iter()
                .filter(|address| !compatibility || !self.external_member(address))
                .map(|address| {
                    let queued = || Ok::<_, String>(self.reserved(address));
                    if let Some(reason) = crate::team::coordination::wait_error(caller == MemberId::LEAD, queued)? {
                        return Err(reason.into());
                    }
                    if compatibility && self.address(address) == Some(caller) {
                        return Err("wait_agents would create a coordination cycle".into());
                    }
                    self.worker_address(address)
                        .map(|(_, member)| member)
                        .ok_or_else(|| format!("unknown {noun} '{address}'"))
                })
                .collect(),
            None => Ok(self
                .members
                .open_ids()
                .filter_map(|id| member_id(id).ok())
                .filter(|&member| member != caller && !self.timeline.awaits_admission(member))
                .collect()),
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn queued(&self, target: MemberId) -> bool {
        worker_id(target).is_ok_and(|worker| self.members.queued(worker))
    }

    /// The members that the join still has to wait for.
    pub(super) fn working(&self) -> Result<Vec<MemberId>, ManagedFault> {
        self.members
            .open_ids()
            .map(super::member_id)
            .filter(|member| member.as_ref().map(|n| self.pending(*n)).unwrap_or(true))
            .collect()
    }

    // During disposal a member still shows as running until transport cleanup completes.
    // No further wake can take its place, so publish its terminal report immediately.
    pub(in crate::run_engine::session::team_sessions) fn awaiting_wake(&self, target: MemberId) -> bool {
        !self.closing && self.pending(target)
    }

    pub(in crate::run_engine::session::team_sessions) fn pending(&self, target: MemberId) -> bool {
        worker_id(target)
            .ok()
            .and_then(|id| self.members.status(id))
            .is_some_and(|status| matches!(status, Status::Pending | Status::Running))
    }

    pub(in crate::run_engine::session::team_sessions) fn wait_compatibility(
        &self,
        targets: &[&str],
        (stamp, timeout_ms): (&super::Stamp, Option<f64>),
    ) -> super::super::waits::Compatibility {
        let peers = targets
            .iter()
            .filter_map(|name| self.hosted.lookup(name))
            .map(|id| (id.number(), self.peer_busy(id)))
            .collect();
        super::super::waits::Compatibility {
            names: targets.iter().map(|s| (*s).to_owned()).collect(),
            peers,
            opened_at: stamp.monotonic_ms,
            timeout_ms,
        }
    }

    /// The targets of a wait that are still in the team, in the order in which they joined it.
    pub(in crate::run_engine::session::team_sessions) fn wait_members(
        &self,
        targets: &[MemberId],
    ) -> Result<Vec<super::super::super::managed_members::MemberView<'_>>, ManagedFault> {
        let mut agents = Vec::with_capacity(targets.len());
        for target in targets.iter().copied().collect::<std::collections::BTreeSet<_>>() {
            let worker = self.members.worker(worker_id(target)?);
            agents.extend(worker.and_then(|worker| worker.member_view(false)));
        }
        Ok(agents)
    }

    pub(in crate::run_engine::session::team_sessions) fn captured_report(
        &mut self,
        caller: MemberId,
        report: &Report,
        budget: f64,
    ) -> Result<Option<serde_json::Value>, ManagedFault> {
        let received = if caller == MemberId::LEAD {
            &mut self.lead_received
        } else {
            self.worker_received.entry(caller).or_default()
        };
        if received.contains(report.id) {
            return Ok(None);
        }
        let row = crate::team::settlement_queue::wait_row(
            &report.worker,
            report.status,
            (&report.text, report.error.as_deref(), report.structured.as_ref()),
            budget,
        )
        .map_err(WireFault::Output)?;
        received.insert(report.id).map_err(WireFault::Run)?;
        if caller == MemberId::LEAD {
            self.notices.claim(report.id);
        }
        Ok(Some(crate::team::settlement_queue::lean_row(&row)))
    }

    pub(in crate::run_engine::session::team_sessions) fn wait_report(
        &mut self,
        caller: MemberId,
        target: MemberId,
        budget: f64,
    ) -> Result<Option<serde_json::Value>, ManagedFault> {
        let worker = worker_id(target)?;
        // A worker that left the team during the wait has no report.
        let Some(settlement) = self.members.settlement_id(worker) else {
            return Ok(None);
        };
        if caller == MemberId::LEAD && self.lead_received.contains(settlement) {
            return Ok(None);
        }
        let Some(report) = self
            .members
            .render_wait_report(worker, budget)
            .map_err(WireFault::Output)?
        else {
            return Ok(None);
        };
        if caller == MemberId::LEAD {
            self.notices.claim(settlement);
            self.lead_received.insert(settlement).map_err(WireFault::Run)?;
        }
        Ok(Some(report))
    }
}
