//! Stage typed rows only for a team with a real observer.
use super::{
    Item, Member, MemberId, NoticeRoute, SpawnRejection, Stamp, State, Status, Timeline, WakeReason, WorkerStatus,
    YieldReason,
};

use super::Role;
use super::publications::{Activation, ActivationKind, ReportUse};
use crate::run_engine::session::host_member_outcome::Status as OutcomeStatus;
use serde_json::value::RawValue;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Admission {
    Unregistered,
    Queued,
    Preparing,
    Accepted,
    Rejected,
}

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn start(
        &mut self,
        id: MemberId,
        stamp: &Stamp,
        (run_id, sender): (Option<String>, Option<String>),
    ) {
        if let Some(member) = self.members.get_mut(&id) {
            member.started_at = Some(stamp.at.clone());
            member.started_ms = Some(stamp.monotonic_ms);
            member.settled_ms = None;
            member.status = State::Running;
            member.runs += 1;
            member.active_runs += 1;
            let activation = if member.runs == 1 {
                ActivationKind::Initial
            } else if sender.is_some() && !member.model_followup {
                ActivationKind::Message
            } else {
                ActivationKind::FollowUp
            };
            member.last_run = run_id;
            self.emit_member(id, stamp, |member| {
                member.last_run.as_ref().map(|run_id| Item::MemberStarted {
                    member: member.name.clone(),
                    run_id: run_id.clone(),
                    conversation_id: member.conversation_id.clone(),
                    activation: Activation {
                        source: activation,
                        sender,
                    },
                })
            });
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn lead_boundary(
        &mut self,
        joined: bool,
        busy: usize,
        stamp: &Stamp,
    ) {
        self.emit_member(MemberId::LEAD, stamp, |member| {
            Some(if joined {
                Item::TeamJoined {
                    member: member.name.clone(),
                    busy,
                    preparing: 0,
                }
            } else {
                Item::LeadReturned {
                    member: member.name.clone(),
                    busy,
                    preparing: 0,
                }
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn lead_yielded(&mut self, workers: bool, stamp: &Stamp) {
        let reason = if workers {
            YieldReason::Workers
        } else {
            YieldReason::Host
        };
        self.emit_member(MemberId::LEAD, stamp, |member| {
            Some(Item::LeadYielded {
                member: member.name.clone(),
                reason,
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn wake(&mut self, reason: WakeReason, stamp: &Stamp) {
        self.pending_wake = Some(reason);
        self.emit_member(MemberId::LEAD, stamp, |member| {
            Some(Item::LeadWoken {
                member: member.name.clone(),
                reason,
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn notice(
        &mut self,
        (workers, route): (Vec<String>, NoticeRoute),
        stamp: Option<&Stamp>,
    ) {
        self.new_information = true;
        if let Some(stamp) = stamp {
            self.emit_member(MemberId::LEAD, stamp, |member| {
                Some(Item::NoticeDelivered {
                    member: member.name.clone(),
                    workers,
                    delivery: route,
                })
            });
        } else {
            self.record();
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn reserve_spawn(
        &mut self,
        id: MemberId,
        context: crate::run_engine::session::managed_request::Context,
    ) {
        if let Some(member) = self.members.get_mut(&id) {
            member.spawn = context;
            member.admission = Admission::Queued;
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn awaits_admission(&self, id: MemberId) -> bool {
        self.members.get(&id).is_some_and(|member| {
            member.attached && matches!(member.admission, Admission::Queued | Admission::Preparing)
        })
    }

    pub(in crate::run_engine::session::team_sessions) fn start_spawn(
        &mut self,
        id: MemberId,
        stamp: Option<&Stamp>,
        needs_setup: bool,
    ) {
        let Some(member) = self
            .members
            .get_mut(&id)
            .filter(|member| member.admission == Admission::Queued)
        else {
            return;
        };
        member.admission = Admission::Preparing;
        if let Some(stamp) = stamp {
            self.emit_member(id, stamp, |member| {
                Some(Item::SpawnRequested {
                    member: member.name.clone(),
                    context: member.spawn,
                })
            });
        } else {
            self.record();
        }
        if !needs_setup {
            self.accept_spawn(id, stamp);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn accept_spawn(&mut self, id: MemberId, stamp: Option<&Stamp>) {
        let Some(member) = self
            .members
            .get_mut(&id)
            .filter(|member| member.admission == Admission::Preparing)
        else {
            return;
        };
        member.admission = Admission::Accepted;
        if let Some(stamp) = stamp {
            self.emit_member(id, stamp, |member| {
                Some(Item::SpawnAccepted {
                    member: member.name.clone(),
                })
            });
        } else {
            self.record();
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn reject_attempt(
        &mut self,
        (member, context, reason): (
            String,
            crate::run_engine::session::managed_request::Context,
            SpawnRejection,
        ),
        (busy, preparing, limit): (usize, usize, usize),
        stamp: &Stamp,
    ) {
        if matches!(reason, SpawnRejection::Capacity | SpawnRejection::Duplicate) {
            self.record();
            self.publication.record((self.sequence, self.origin), stamp, || {
                Some(Item::SpawnRequested {
                    member: member.clone(),
                    context,
                })
            });
        }
        if matches!(reason, SpawnRejection::Capacity) {
            self.emit_member(MemberId::LEAD, stamp, |lead| {
                Some(Item::WorkerBudgetExhausted {
                    member: lead.name.clone(),
                    budget: "workers",
                    action: "exhausted",
                    limit,
                })
            });
        }
        self.record();
        self.publication.record((self.sequence, self.origin), stamp, || {
            Some(Item::SpawnRejected {
                member,
                reason,
                code: reason.code(),
                busy,
                preparing,
                limit,
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn reject_spawn(
        &mut self,
        (id, reason): (MemberId, SpawnRejection),
        (busy, preparing, limit): (usize, usize, usize),
        stamp: &Stamp,
    ) {
        let Some(member) = self
            .members
            .get_mut(&id)
            .filter(|member| matches!(member.admission, Admission::Preparing | Admission::Queued))
        else {
            return;
        };
        member.admission = Admission::Rejected;
        let code = reason.code();
        self.emit_member(id, stamp, |member| {
            Some(Item::SpawnRejected {
                member: member.name.clone(),
                reason,
                code,
                busy,
                preparing,
                limit,
            })
        });
        if matches!(reason, SpawnRejection::Setup) {
            self.emit_member(id, stamp, |member| {
                Some(Item::SpawnFailed {
                    member: member.name.clone(),
                    reason: "setup",
                    code,
                })
            });
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn observe_close(&mut self, id: MemberId, stamp: &Stamp) {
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
        let status = match status {
            Status::Completed => WorkerStatus::Completed,
            Status::Failed if timed_out => WorkerStatus::Timeout,
            Status::Failed => WorkerStatus::Failed,
            Status::Closed => WorkerStatus::Cancelled,
            Status::Running | Status::Pending => return,
        };
        self.emit_member(id, stamp, |member| {
            Some(Item::WorkerSettled {
                member: member.name.clone(),
                status,
                run_id: member.last_run.clone(),
                usage: member
                    .last_run_usage
                    .clone()
                    .map(|usage| ReportUse::Engine(Box::new(usage))),
            })
        });
        self.emit_member(id, stamp, |member| {
            Some(Item::SlotReleased {
                member: member.name.clone(),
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
                        .map(|usage| ReportUse::Engine(Box::new(usage))),
                )
            },
            |(run, usage)| (Some(run), Some(ReportUse::Host(usage))),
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

    pub(in crate::run_engine::session::team_sessions) fn listen(&mut self, enabled: bool) {
        self.publication.listen(enabled);
    }

    pub(in crate::run_engine::session::team_sessions) fn observing(&self) -> bool {
        self.publication.observing()
    }

    pub(in crate::run_engine::session::team_sessions) fn worker_attached(&mut self, member: serde_json::Value) {
        self.publication.attached(member);
    }

    pub(in crate::run_engine::session::team_sessions) fn message_accepted(
        &mut self,
        record: super::super::mailbox::Record,
    ) {
        self.publication.message(record);
    }

    pub(in crate::run_engine::session::team_sessions) fn publish(
        &mut self,
        team_id: &str,
        depth: u32,
    ) -> Result<Option<String>, serde_json::Error> {
        self.publication.publish(team_id, depth)
    }

    pub(in crate::run_engine::session::team_sessions) fn emit_member(
        &mut self,
        id: MemberId,
        stamp: &Stamp,
        event: impl FnOnce(&Member) -> Option<Item>,
    ) {
        self.record();
        if let Some(member) = self.members.get(&id) {
            self.publication
                .record((self.sequence, self.origin), stamp, || event(member));
        }
    }
}
