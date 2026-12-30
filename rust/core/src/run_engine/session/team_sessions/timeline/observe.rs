//! Stage typed rows only for a team with a real observer.
use super::super::resident::AgentTeamMember;
use super::activation::{Activation, ActivationKind};
use super::spawns::Admission;
use super::{Item, Member, MemberId, NoticeRoute, Stamp, State, Timeline, WakeReason, YieldReason};

#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Ancestry {
    pub(in crate::run_engine::session::team_sessions) depth: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine::session::team_sessions) parent_team_id: Option<String>,
}

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn prepared(
        &mut self,
        id: MemberId,
        stamp: &Stamp,
        (run, sender): (Option<&str>, String),
    ) {
        let Some(run) = run else { return };
        if let Some(member) = self.members.get_mut(&id) {
            if member.starts {
                self.start(id, stamp, (Some(run.to_owned()), Some(sender)));
            } else if member.admission == Admission::Joined {
                member.last_run = Some(run.to_owned());
            }
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn start(
        &mut self,
        id: MemberId,
        stamp: &Stamp,
        (run_id, sender): (Option<String>, Option<String>),
    ) {
        if let Some(member) = self.members.get_mut(&id) {
            if member.active_runs > 0 && run_id.is_some() && member.last_run == run_id {
                return;
            }
            member.started_at = Some(stamp.at.clone());
            member.started_ms = Some(stamp.monotonic_ms);
            member.settled_ms = None;
            member.status = State::Running;
            member.runs += 1;
            member.active_runs += 1;
            let cause = self.activations.remove(&id).unwrap_or_else(|| Activation {
                source: if member.runs == 1 {
                    ActivationKind::Initial
                } else if sender.is_some() && !member.model_followup {
                    ActivationKind::Woken(WakeReason::Message)
                } else {
                    ActivationKind::FollowUp
                },
                sender,
            });
            member.last_run = run_id;
            let accepted = std::mem::take(&mut member.starts);
            self.emit_member(id, stamp, |member| {
                member.last_run.as_ref().map(|run_id| Item::MemberStarted {
                    member: member.name.clone(),
                    run_id: run_id.clone(),
                    conversation_id: member.conversation_id.clone(),
                    activation: cause,
                })
            });
            if accepted {
                self.accepted.push((id, stamp.clone()));
            }
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn lead_boundary(
        &mut self,
        joined: bool,
        (busy, preparing): (usize, usize),
        stamp: &Stamp,
    ) {
        self.emit_member(MemberId::LEAD, stamp, |member| {
            Some(if joined {
                Item::TeamJoined {
                    member: member.name.clone(),
                    busy,
                    preparing,
                }
            } else {
                Item::LeadReturned {
                    member: member.name.clone(),
                    busy,
                    preparing,
                }
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn run_budget_exhausted(
        &mut self,
        id: MemberId,
        budget: &'static str,
        stamp: &Stamp,
    ) {
        self.emit_member(id, stamp, |member| {
            Some(Item::RunBudgetExhausted {
                member: member.name.clone(),
                budget,
                action: "exhausted",
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn lead_yielded(&mut self, reason: YieldReason, stamp: &Stamp) {
        self.emit_member(MemberId::LEAD, stamp, |member| {
            Some(Item::LeadYielded {
                member: member.name.clone(),
                reason,
            })
        });
    }

    pub(in crate::run_engine::session::team_sessions) const fn wakes_lead(&self) -> bool {
        self.pending_wake.is_some()
    }

    pub(in crate::run_engine::session::team_sessions) fn wake(&mut self, reason: WakeReason, stamp: &Stamp) {
        // A report stays the cause of the next run, whatever else wakes the lead before it.
        if !matches!(self.pending_wake, Some(WakeReason::Settlement)) {
            self.pending_wake = Some(reason);
        }
        self.woken(MemberId::LEAD, reason);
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

    pub(in crate::run_engine::session::team_sessions) fn listen(&mut self, enabled: bool) {
        self.publication.listen(enabled);
    }

    pub(in crate::run_engine::session::team_sessions) fn observing(&self) -> bool {
        self.publication.observing()
    }

    pub(in crate::run_engine::session::team_sessions) fn member_attached(&mut self, member: AgentTeamMember) {
        self.publication.attached(member);
    }

    pub(in crate::run_engine::session::team_sessions) fn worker_joined(
        &mut self,
        id: MemberId,
        member: AgentTeamMember,
    ) {
        self.publication.joined(id, member);
    }

    /// Observers read about the task of a worker after the worker has joined the team.
    pub(in crate::run_engine::session::team_sessions) fn task_accepted(
        &mut self,
        id: MemberId,
        record: super::super::mailbox::Record,
    ) {
        self.received(&record);
        if self.awaits_admission(id) {
            self.publication.hold_task(id, record);
        } else {
            self.publication.message(record);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn message_accepted(
        &mut self,
        record: super::super::mailbox::Record,
    ) {
        self.received(&record);
        self.publication.message(record);
    }

    pub(in crate::run_engine::session::team_sessions) fn publish_acceptances(&mut self) {
        for (id, stamp) in std::mem::take(&mut self.accepted) {
            self.spawn_accepted(id, &stamp);
        }
    }
    pub(in crate::run_engine::session::team_sessions) fn publish(
        &mut self,
        team_id: &str,
    ) -> Result<Option<String>, serde_json::Error> {
        self.flush_starts();
        self.publication.publish(team_id, &self.ancestry)
    }

    pub(super) fn flush_starts(&mut self) {
        // The workers of one batch start together, before the first of them is reported as accepted.
        self.publish_acceptances();
        for (id, stamp) in std::mem::take(&mut self.first_requests) {
            self.model_requested(id, &stamp);
        }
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

impl super::Timeline {
    pub(in crate::run_engine::session::team_sessions) fn report_lead(
        &mut self,
        opening: Option<(&Stamp, String)>,
        (model, terminal): (bool, Option<super::Terminal>),
        stamp: &Stamp,
    ) {
        if let Some((start, run)) = opening {
            self.start(MemberId::LEAD, start, (Some(run), None));
        }
        if model {
            self.model(MemberId::LEAD, stamp);
        }
        if let Some(terminal) = terminal {
            self.finish(MemberId::LEAD, terminal, stamp);
        }
    }
}
