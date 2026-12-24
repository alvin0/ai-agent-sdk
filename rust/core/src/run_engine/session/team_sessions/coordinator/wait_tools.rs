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
        addresses: Option<&[&str]>,
    ) -> Result<Vec<MemberId>, String> {
        match addresses {
            Some(addresses) => addresses
                .iter()
                .map(|address| {
                    let member = self
                        .members
                        .lookup(address)
                        .and_then(|id| member_id(id).ok())
                        .ok_or_else(|| format!("unknown worker '{address}'"))?;
                    if caller != MemberId::LEAD && self.timeline.awaits_admission(member) {
                        return Err("cannot peer-wait on a queued worker; return work to the lead".into());
                    }
                    Ok(member)
                })
                .collect(),
            None => Ok(self
                .members
                .open_ids()
                .filter_map(|id| member_id(id).ok())
                .filter(|&member| {
                    member != caller && (caller == MemberId::LEAD || !self.timeline.awaits_admission(member))
                })
                .collect()),
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn queued(&self, target: MemberId) -> bool {
        worker_id(target).is_ok_and(|worker| self.members.queued(worker))
    }

    pub(in crate::run_engine::session::team_sessions) fn pending(&self, target: MemberId) -> bool {
        worker_id(target)
            .ok()
            .and_then(|id| self.members.status(id))
            .is_some_and(|status| matches!(status, Status::Pending | Status::Running))
    }

    pub(in crate::run_engine::session::team_sessions) fn wait_compatibility(
        &self,
        targets: &[MemberId],
        (stamp, timeout_ms): (&super::Stamp, Option<f64>),
    ) -> Result<super::super::waits::Compatibility, ManagedFault> {
        let names = targets
            .iter()
            .map(|&target| self.member_name(target).map(str::to_owned))
            .collect::<Result<_, _>>()?;
        Ok(super::super::waits::Compatibility {
            names,
            opened_at: stamp.monotonic_ms,
            timeout_ms,
        })
    }

    /// The targets of a wait that are still in the team.
    pub(in crate::run_engine::session::team_sessions) fn wait_members(
        &self,
        targets: &[MemberId],
    ) -> Result<Vec<super::super::super::managed_members::MemberView<'_>>, ManagedFault> {
        let mut agents = Vec::with_capacity(targets.len());
        for &target in targets {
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
        use crate::team::settlement_queue::Status as ReportStatus;
        let received = if caller == MemberId::LEAD {
            &mut self.lead_received
        } else {
            self.worker_received.entry(caller).or_default()
        };
        if received.contains(report.id) {
            return Ok(None);
        }
        let status = match report.status {
            ReportStatus::Completed => ReportStatus::Completed,
            ReportStatus::Failed | ReportStatus::Timeout => ReportStatus::Failed,
            ReportStatus::Cancelled => ReportStatus::Cancelled,
        };
        let row = crate::team::settlement_queue::model_report(
            &report.worker,
            status,
            (&report.text, report.error.as_deref(), report.structured.as_ref()),
            budget,
        )
        .map_err(WireFault::Output)?;
        received.insert(report.id).map_err(WireFault::Run)?;
        if caller == MemberId::LEAD {
            self.notices.claim(report.id);
        }
        Ok(Some(row))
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
