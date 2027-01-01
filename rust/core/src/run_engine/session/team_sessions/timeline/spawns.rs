//! The steps of a spawn that observers read about.
use super::{Item, MemberId, SpawnRejection, Stamp, Timeline};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Admission {
    Unregistered,
    Queued,
    Preparing,
    /// In the team, but the host has not delivered its task yet.
    Joined,
    Accepted,
    Rejected,
}

impl Admission {
    pub(super) fn awaiting(self) -> bool {
        matches!(self, Self::Queued | Self::Preparing)
    }
}

impl Timeline {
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
        self.members
            .get(&id)
            .is_some_and(|member| member.attached && member.admission.awaiting())
    }

    /// Whether the member takes part in the team. A refused spawn never does.
    pub(in crate::run_engine::session::team_sessions) fn joined(&self, id: MemberId) -> bool {
        self.members.get(&id).is_some_and(|member| {
            member.attached
                && matches!(
                    member.admission,
                    Admission::Joined | Admission::Accepted | Admission::Unregistered
                )
        })
    }

    pub(in crate::run_engine::session::team_sessions) fn join(&mut self, id: MemberId) {
        if let Some(member) = self.members.get_mut(&id) {
            member.admission = Admission::Joined;
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn start_spawn(&mut self, id: MemberId, stamp: Option<&Stamp>) {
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
    }

    pub(in crate::run_engine::session::team_sessions) fn preparing(&self, id: MemberId) -> bool {
        self.members
            .get(&id)
            .is_some_and(|member| member.admission == Admission::Preparing)
    }

    /// Observers read about it after the first run has started. A worker that is held for
    /// others starts later, so they read about it at once.
    pub(in crate::run_engine::session::team_sessions) fn accept_spawn(
        &mut self,
        id: MemberId,
        stamp: Option<&Stamp>,
        held: bool,
    ) {
        let Some(member) = self
            .members
            .get_mut(&id)
            .filter(|member| matches!(member.admission, Admission::Preparing | Admission::Joined))
        else {
            return;
        };
        member.admission = Admission::Accepted;
        member.starts = !held;
        match stamp {
            Some(stamp) if held => self.spawn_accepted(id, stamp),
            Some(stamp) => {
                if let Some(run) = member.last_run.take() {
                    self.start(id, stamp, (Some(run), None));
                }
            }
            None => self.record(),
        }
    }

    pub(super) fn spawn_accepted(&mut self, id: MemberId, stamp: &Stamp) {
        self.emit_member(id, stamp, |member| {
            Some(Item::SpawnAccepted {
                member: member.name.clone(),
            })
        });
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
        let full = matches!(reason, SpawnRejection::Capacity | SpawnRejection::Queue);
        if full || matches!(reason, SpawnRejection::Duplicate) {
            self.record();
            self.publication.record((self.sequence, self.origin), stamp, || {
                Some(Item::SpawnRequested {
                    member: member.clone(),
                    context,
                })
            });
        }
        if full {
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
        let Some(member) = self.members.get_mut(&id).filter(|member| {
            matches!(
                member.admission,
                Admission::Queued | Admission::Preparing | Admission::Joined
            )
        }) else {
            return;
        };
        member.admission = Admission::Rejected;
        self.publication.rejected(id);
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
}
