//! Publish what ends with a worker: its slot, its last result and its membership.
use super::publications::{ReportUse, TeamSettlementUsage};
use super::{Item, MemberId, Role, Stamp, State, Status, Timeline, WorkerStatus};
use crate::run_engine::session::host_member_outcome::Status as OutcomeStatus;
use serde_json::value::RawValue;

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn active_workers(&self) -> bool {
        self.members
            .iter()
            .any(|(id, row)| *id != MemberId::LEAD && row.attached && row.active_runs > 0)
    }

    /// The team is gone, so its last snapshot names no members.
    pub(in crate::run_engine::session::team_sessions) fn forget_members(&mut self) -> Option<super::Member> {
        let lead = self.members.remove(&MemberId::LEAD).map(|member| *member);
        self.members.clear();
        self.activations.clear();
        lead
    }

    pub(in crate::run_engine::session::team_sessions) fn restore_lead(&mut self, lead: Option<super::Member>) {
        if let Some(lead) = lead {
            self.members.insert(MemberId::LEAD, Box::new(lead));
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn observe_close(&mut self, id: MemberId, stamp: &Stamp) {
        self.release_slot(id, stamp);
        self.member_closed(id, stamp);
    }

    pub(in crate::run_engine::session::team_sessions) fn member_closed(&mut self, id: MemberId, stamp: &Stamp) {
        self.emit_member(id, stamp, |member| {
            Some(Item::MemberClosed {
                member: member.name.clone(),
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn observe_settlement(
        &mut self,
        id: MemberId,
        (status, timed_out): (Status, bool),
        stamp: &Stamp,
    ) {
        // A stopped worker frees its slot before its last result is known.
        let stopped = matches!(status, Status::Closed);
        if stopped {
            self.finish_prepared(id, stamp);
            self.release_slot(id, stamp);
        }
        self.emit_settled(id, (status, timed_out), stamp);
        if !stopped {
            self.release_slot(id, stamp);
        }
    }

    // A host can dispose the team after admission but before the worker enters the engine.
    fn finish_prepared(&mut self, id: MemberId, stamp: &Stamp) {
        use crate::run_engine::{report::UsageReport, usage::Usage};
        let Some(member) = self.members.get(&id).filter(|member| member.active_runs > 0) else {
            return;
        };
        let elapsed = stamp.monotonic_ms - member.started_ms.unwrap_or(stamp.monotonic_ms);
        self.finish(
            id,
            super::Terminal {
                at: stamp.at.clone(),
                ms: elapsed.max(0.),
                status: super::OperationStatus::Aborted,
                usage: UsageReport::new(&Usage::default().finish(), &[]).to_team_report(),
                budget: None,
                yielded: false,
            },
            stamp,
        );
    }

    /// The end of the last run of a worker. Without a stamp nobody observes the team.
    pub(in crate::run_engine::session::team_sessions) fn worker_ended(
        &mut self,
        id: MemberId,
        ended: (Status, bool),
        (stamp, defer): (Option<&Stamp>, bool),
    ) {
        if defer {
            self.run_ended(id, ended, stamp);
            self.pending_releases.push(id);
            return;
        }
        self.worker_settled(id, ended);
        if let Some(stamp) = stamp {
            self.observe_settlement(id, ended, stamp);
        } else {
            self.record();
            if self.gives_slot(id) {
                self.record();
            }
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn release_after_idle(&mut self, stamp: &Stamp) {
        for id in std::mem::take(&mut self.pending_releases) {
            self.release_slot(id, stamp);
        }
    }

    /// A worker without a run gives its slot back. Its rejection has told the rest.
    pub(in crate::run_engine::session::team_sessions) fn setup_ended(&mut self, id: MemberId, stamp: Option<&Stamp>) {
        self.worker_settled(id, (Status::Failed, false));
        if let Some(stamp) = stamp {
            self.release_slot(id, stamp);
        } else if self.gives_slot(id) {
            self.record();
        }
    }

    /// The end of a run that another run of the worker follows at once. The slot stays taken.
    pub(in crate::run_engine::session::team_sessions) fn run_ended(
        &mut self,
        id: MemberId,
        ended: (Status, bool),
        stamp: Option<&Stamp>,
    ) {
        self.worker_settled(id, ended);
        if let Some(stamp) = stamp {
            self.emit_settled(id, ended, stamp);
        } else {
            self.record();
        }
    }

    fn emit_settled(&mut self, id: MemberId, (status, timed_out): (Status, bool), stamp: &Stamp) {
        let status = match status {
            Status::Completed => WorkerStatus::Completed,
            Status::Failed if timed_out => WorkerStatus::Timeout,
            Status::Failed => WorkerStatus::Failed,
            Status::Closed => WorkerStatus::Cancelled,
            Status::Running | Status::Pending => return,
        };
        if let Some(member) = self.members.get_mut(&id) {
            member.last_settlement = Some((member.last_run.clone(), false));
        }
        self.emit_member(id, stamp, |member| {
            Some(Item::WorkerSettled {
                member: member.name.clone(),
                status,
                run_id: member.last_run.clone(),
                usage: member
                    .last_run_usage
                    .clone()
                    .map(|usage| TeamSettlementUsage(ReportUse::Engine(Box::new(usage)))),
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn holds_slot(&self, id: MemberId) -> bool {
        self.joined(id) && self.members.get(&id).is_some_and(|member| !member.slot_released)
    }

    /// A slot whose release is still to be told is free already.
    pub(in crate::run_engine::session::team_sessions) fn held_slots(&self) -> usize {
        let holds = |&&id: &&MemberId| self.holds_slot(id) && !self.pending_releases.contains(&id);
        self.members.keys().filter(holds).count()
    }

    fn gives_slot(&mut self, id: MemberId) -> bool {
        self.members
            .get_mut(&id)
            .is_some_and(|member| !std::mem::replace(&mut member.slot_released, true))
    }

    pub(in crate::run_engine::session::team_sessions) fn release_slot(&mut self, id: MemberId, stamp: &Stamp) {
        if !self.gives_slot(id) {
            return;
        }
        self.emit_member(id, stamp, |member| {
            Some(Item::SlotReleased {
                member: member.name.clone(),
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn remote_settled(
        &mut self,
        name: &str,
        status: OutcomeStatus,
        stamp: &Stamp,
    ) {
        let status = match status {
            OutcomeStatus::Completed => WorkerStatus::Completed,
            OutcomeStatus::Failed => WorkerStatus::Failed,
            OutcomeStatus::Timeout => WorkerStatus::Timeout,
            OutcomeStatus::Cancelled => WorkerStatus::Cancelled,
        };
        self.record();
        self.publication.record((self.sequence, self.origin), stamp, || {
            Some(Item::WorkerSettled {
                member: name.into(),
                status,
                run_id: None,
                usage: None,
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn host_outcome(
        &mut self,
        id: MemberId,
        (status, report): (OutcomeStatus, Option<(String, Box<RawValue>)>),
        stamp: &Stamp,
    ) {
        let Some(member) = self.members.get_mut(&id) else {
            return;
        };
        let (state, status) = match status {
            OutcomeStatus::Completed => (State::Completed, WorkerStatus::Completed),
            OutcomeStatus::Failed => (State::Failed, WorkerStatus::Failed),
            OutcomeStatus::Timeout => (State::Timeout, WorkerStatus::Timeout),
            OutcomeStatus::Cancelled => (State::Cancelled, WorkerStatus::Cancelled),
        };
        member.settled_at = Some(stamp.at.clone());
        if member.active_runs == 0 {
            member.status = state;
        }
        if matches!(member.role, Role::Lead) {
            return;
        }
        let explicit = report.is_some();
        let (run, usage) = report.map_or_else(
            || {
                (
                    member.last_run.clone(),
                    member
                        .last_run_usage
                        .clone()
                        .filter(|_| member.active_runs == 0)
                        .map(|usage| TeamSettlementUsage(ReportUse::Engine(Box::new(usage)))),
                )
            },
            |(run, usage)| (Some(run), Some(TeamSettlementUsage(ReportUse::Host(usage)))),
        );
        if member
            .last_settlement
            .as_ref()
            .is_some_and(|(prior, had_report)| prior == &run && (*had_report || !explicit))
        {
            return;
        }
        member.last_settlement = Some((run.clone(), explicit));
        self.emit_member(id, stamp, |member| {
            Some(Item::WorkerSettled {
                member: member.name.clone(),
                status,
                run_id: run,
                usage,
            })
        });
    }
}
