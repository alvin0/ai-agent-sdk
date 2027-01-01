//! Store public outcomes with the accepted local member identity.
use super::super::{JsonTeamSessions, timeline::TeamSettlementUsage};
use super::{Coordinator, Fault, ManagedFault, MemberId, TeamRun, WireFault, decode, worker_id};
use crate::run_engine::session::{
    Stamp,
    host_member_outcome::{HostOutcome, HostReport, Input},
};
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command<T = Input, U = Report> {
    member: String,
    outcome: T,
    stamp: Stamp,
    report: Option<U>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Report {
    run_id: String,
    usage: Box<RawValue>,
}

impl From<Report> for TeamSettlementUsage {
    fn from(report: Report) -> Self {
        Self::host(report.run_id, report.usage)
    }
}

impl JsonTeamSessions {
    pub fn record_member_outcome(&mut self, input: &str) -> Result<String, ManagedFault> {
        let record: Command = decode(input)?;
        self.0.record_member_outcome(record, HostOutcome::checked)?;
        self.publish_wait_boundary(&(), Vec::new())
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn external_outcome(
        &mut self,
        member: String,
        (outcome, report): (HostOutcome, Option<TeamSettlementUsage>),
        stamp: Stamp,
    ) -> Result<(), ManagedFault> {
        self.record_member_outcome(
            Command {
                member,
                outcome,
                stamp,
                report,
            },
            Ok,
        )
    }

    fn record_member_outcome<T, U: Into<TeamSettlementUsage>>(
        &mut self,
        record: Command<T, U>,
        check: impl FnOnce(T) -> Result<HostOutcome, WireFault>,
    ) -> Result<(), ManagedFault> {
        let Command {
            member,
            outcome,
            stamp,
            report,
        } = record;
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let Some(row) = owner.address(&member) else {
            let peer = owner
                .peers
                .hosted
                .lookup(&member)
                .and_then(|id| owner.peers.hosted.get_mut(id))
                .filter(|peer| !peer.remote())
                .ok_or_else(|| ManagedFault::Roster {
                    code: "TEAM_UNKNOWN_MEMBER",
                    message: format!("unknown local A2A member '{member}'"),
                })?;
            let result = check(outcome)?;
            owner.timeline.remote_settled(&member, result.status(), &stamp);
            peer.outcome = Some(result);
            return Ok(());
        };
        let outcome = check(outcome)?;
        let status = outcome.status();
        if row == MemberId::LEAD {
            owner.lead_run.failure = outcome.error().map(str::to_owned);
            owner.lead_outcome_override = Some(outcome);
        } else {
            let order = self
                .next_settlement
                .checked_add(1)
                .ok_or(WireFault::Run(Fault::IdExhausted))?;
            owner.members.install_host_outcome(worker_id(row)?, outcome)?;
            self.next_settlement = order;
            self.settlement_order.insert(row, order);
        }
        owner
            .timeline
            .host_outcome(row, (status, report.map(Into::into)), &stamp);
        Ok(())
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn has_recorded_member(&self, member: MemberId) -> bool {
        worker_id(member)
            .ok()
            .and_then(|worker| self.members.worker(worker))
            .is_some_and(|worker| worker.has_host_outcome())
    }

    pub(in crate::run_engine::session::team_sessions) fn has_recorded_report(
        &self,
        receipt: crate::team::settlement_queue::SettlementId,
    ) -> bool {
        let [first, second, third, fourth, ..] = receipt.0.to_le_bytes();
        let id = super::WorkerId::from_slot(u32::from_le_bytes([first, second, third, fourth]));
        self.members.settlement_id(id) == Some(receipt)
            && self.members.worker(id).is_some_and(|worker| worker.has_host_outcome())
    }

    pub(in crate::run_engine::session::team_sessions) fn take_recorded_report(
        &mut self,
        sender: MemberId,
        target: MemberId,
        budget: f64,
    ) -> Result<HostReport, ManagedFault> {
        let Ok(worker) = worker_id(target) else {
            return Ok(HostReport::Missing);
        };
        self.members
            .take_host_result(worker, sender.0, budget)
            .map_err(|error| WireFault::Output(error).into())
    }
}
