//! The lead of a collaborating team meets its members before its turn ends.
use super::super::{
    commands::codec::Timer,
    local_loop::{Dismissal, Waiting},
    timeline::Item,
};
use super::{
    Coordinator, Fault, JsonSession, ManagedFault, MemberId, Message, Stamp, TeamRun, WireFault,
    closing::CancellationId, content, member_id,
};
use crate::{
    leaf::constants::MAX_TIMER_MS,
    model::ExtraFields,
    run_engine::{EffectId, Step},
};
use serde_json::json;

const IDLE: &str = concat!(
    "All collaboration members are idle. Read task_list for shared findings and any ",
    "unfinished tasks, then synthesize the answer or explicitly resume needed work.",
);
pub(super) const EXPIRED: &str = concat!(
    "Collaboration join deadline expired. Active members, including pending workers, ",
    "were cancelled; read task_list and report unfinished work explicitly.",
);

/// The work that the lead has not heard about, and the meeting it waits in.
#[derive(Default)]
pub(super) struct Meetings {
    work: u64,
    heard: u64,
    current: Option<Meeting>,
}

struct Meeting {
    effect: EffectId,
    expires_at: Option<f64>,
    dismissed: Option<Dismissed>,
    /// When a member last ended its work.
    settled: Option<Stamp>,
}

struct Dismissed {
    cancellation: CancellationId,
    targets: Vec<MemberId>,
    expired: bool,
}

pub(in crate::run_engine::session::team_sessions) enum Tick {
    Waits(Option<f64>),
    Dismisses(Waiting),
}

impl Meetings {
    fn waits_until(&self) -> Option<&Meeting> {
        self.current.as_ref().filter(|meeting| meeting.dismissed.is_none())
    }
}

impl Coordinator {
    /// A member did something that the lead must hear about.
    pub(super) fn note_work(&mut self) {
        if let Some(shared) = &mut self.collaboration {
            shared.meetings.work += 1;
        }
    }

    pub(super) fn note_settled(&mut self, stamp: Option<&Stamp>) {
        if let Some(shared) = &mut self.collaboration
            && let Some(meeting) = &mut shared.meetings.current
        {
            meeting.settled = stamp.cloned();
        }
    }

    pub(super) fn end_meeting(&mut self) {
        if let Some(shared) = &mut self.collaboration {
            shared.meetings.current = None;
        }
    }

    /// The lead stops before its turn ends when it has members.
    pub(in crate::run_engine::session::team_sessions) fn meets(&self) -> bool {
        self.collaboration.is_some() && !self.closing && self.members.open_ids().next().is_some()
    }

    fn attendees(&self, active: bool) -> impl Iterator<Item = MemberId> + '_ {
        self.members
            .open_ids()
            .filter_map(|id| member_id(id).ok())
            .filter(move |member| !active || self.pending(*member))
    }

    /// A lead that can continue waits for the active members. One that cannot cancels them all.
    pub(in crate::run_engine::session::team_sessions) fn awaits_members(&self, continues: bool) -> bool {
        self.collaboration.is_some() && !self.closing && self.attendees(continues).next().is_some()
    }

    pub(in crate::run_engine::session::team_sessions) fn meeting_has_news(&self) -> bool {
        self.collaboration
            .as_ref()
            .is_some_and(|shared| shared.meetings.work != shared.meetings.heard)
    }

    /// Tell the lead that the work of its members is over.
    pub(in crate::run_engine::session::team_sessions) fn adjourn(
        &mut self,
        lead: &mut JsonSession,
    ) -> Result<(), ManagedFault> {
        self.tell_lead(lead, IDLE)
    }

    /// A line of the team itself. The member reads it as it is.
    pub(super) fn team_message(&mut self, text: &str) -> Result<Message, ManagedFault> {
        let (kind, producer) = crate::team::board_tools::NOTICE_SOURCE;
        Ok(Message {
            role: "user".into(),
            content: vec![content(text.into())],
            extra: ExtraFields::from_iter([
                ("source".into(), json!({"kind":kind,"producer":producer})),
                ("id".into(), json!(self.identity.allocate()?)),
            ]),
        })
    }

    pub(super) fn tell_lead(&mut self, lead: &mut JsonSession, text: &str) -> Result<(), ManagedFault> {
        if let Some(shared) = &mut self.collaboration {
            shared.meetings.heard = shared.meetings.work;
        }
        lead.inject_message(self.team_message(text)?)?;
        self.lead_run.owed |= lead.active.is_none();
        Ok(())
    }

    fn expire_meeting(&mut self, lead: &mut JsonSession, stamp: &Stamp) -> Result<(), ManagedFault> {
        if self.has_reports_for_running_lead() {
            self.deliver_next_notice(lead, Some(stamp))?;
        }
        if let Some(limit) = self.collaboration.as_ref().and_then(|shared| shared.deadline) {
            self.timeline.emit_member(MemberId::LEAD, stamp, |_| {
                Some(Item::JoinBudgetExhausted {
                    member: self.lead_name.clone(),
                    budget: "collaboration-join",
                    action: "exhausted",
                    limit,
                })
            });
        }
        self.tell_lead(lead, EXPIRED)
    }
}

impl TeamRun {
    /// Park a lead that stopped at the end of its turn.
    pub(in crate::run_engine::session::team_sessions) fn enter_meeting(
        &mut self,
        session: &mut JsonSession,
        stamp: &Stamp,
    ) -> Result<Option<Waiting>, ManagedFault> {
        let Some((continues, active)) = session
            .active
            .as_mut()
            .and_then(|active| active.run.ending_door().zip(Some(active)))
        else {
            return Ok(None);
        };
        let effect = active.run.next_id().map_err(WireFault::Run)?;
        let budget = active.run.ending_budget();
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if let Some(budget) = budget.filter(|_| !std::mem::replace(&mut owner.lead_run.out_of_budget, true)) {
            owner.timeline.run_budget_exhausted(MemberId::LEAD, budget, stamp);
        }
        let shared = owner
            .collaboration
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let delay = shared
            .deadline
            .filter(|_| continues)
            .map(|ms| f64::from(u32::try_from(ms).map_or(MAX_TIMER_MS, |ms| ms.min(MAX_TIMER_MS))));
        shared.meetings.current = Some(Meeting {
            effect,
            expires_at: delay.map(|ms| stamp.monotonic_ms + ms),
            dismissed: None,
            settled: None,
        });
        if continues {
            return Ok(Some(Waiting::listen(effect, delay)));
        }
        self.dismiss(false)
    }

    /// Cancel the members that keep the lead from its end.
    fn dismiss(&mut self, expired: bool) -> Result<Option<Waiting>, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let targets = owner.attendees(expired).collect::<Vec<_>>();
        if targets.is_empty() {
            return Ok(None);
        }
        for &target in &targets {
            self.begin_close_worker(target)?;
        }
        let cancellation = self.next_cancellation()?;
        let meeting = self
            .managed
            .as_mut()
            .and_then(|owner| owner.collaboration.as_mut())
            .and_then(|shared| shared.meetings.current.as_mut())
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        meeting.dismissed = Some(Dismissed {
            cancellation,
            targets: targets.clone(),
            expired,
        });
        let dismissal = Dismissal { cancellation, targets };
        Ok(Some(Waiting::dismiss(meeting.effect, dismissal)))
    }

    /// The clock of a waiting lead. A message to the lead does not end its meeting.
    pub(in crate::run_engine::session::team_sessions) fn tick_meeting(
        &mut self,
        member: MemberId,
        timer: &Timer,
    ) -> Result<Option<Tick>, ManagedFault> {
        let held = self
            .managed
            .as_mut()
            .is_some_and(|owner| owner.waits_at_door(timer.effect));
        if held && member == MemberId::LEAD {
            return Ok(Some(Tick::Waits(None)));
        }
        let Some(meeting) = self
            .managed
            .as_ref()
            .filter(|_| member == MemberId::LEAD)
            .and_then(|owner| owner.collaboration.as_ref()?.meetings.waits_until())
            .filter(|meeting| meeting.effect == timer.effect)
        else {
            return Ok(None);
        };
        let remaining = meeting.expires_at.map(|end| end - timer.stamp.monotonic_ms);
        if timer.interrupted || remaining.is_none_or(|ms| ms > 0.0) {
            return Ok(Some(Tick::Waits(remaining)));
        }
        Ok(Some(self.dismiss(true)?.map_or(Tick::Waits(None), Tick::Dismisses)))
    }

    /// Close the cancelled members once their runs have stopped.
    pub(in crate::run_engine::session::team_sessions) fn finish_dismissal(
        &mut self,
        cancellation: CancellationId,
        stamp: &Stamp,
    ) -> Result<bool, ManagedFault> {
        let dismissed = self
            .managed
            .as_mut()
            .and_then(|owner| owner.collaboration.as_mut())
            .and_then(|shared| shared.meetings.current.as_mut())
            .and_then(|meeting| meeting.dismissed.as_mut())
            .filter(|dismissed| dismissed.cancellation == cancellation);
        let Some(dismissed) = dismissed else {
            return Ok(false);
        };
        for target in std::mem::take(&mut dismissed.targets) {
            if self.sessions.contains_key(&target) {
                self.close_worker_state(target, stamp, (true, false))?;
            }
        }
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        self.newly_ready.extend(owner.ready(Some(stamp))?);
        Ok(true)
    }

    /// The time at which a waiting lead can go on.
    pub(in crate::run_engine::session::team_sessions) fn adjourned(&mut self) -> Option<Stamp> {
        let owner = self.managed.as_mut()?;
        if let Some(opened) = owner.opened_door() {
            return Some(opened);
        }
        if owner.closing || owner.attendees(true).next().is_some() {
            return None;
        }
        let meeting = owner.collaboration.as_mut()?.meetings.current.as_mut()?;
        meeting.settled.take().filter(|_| meeting.dismissed.is_none())
    }

    pub(in crate::run_engine::session::team_sessions) fn leave_meeting(
        &mut self,
        lead: &mut JsonSession,
        stamp: &Stamp,
    ) -> Result<Step, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if owner.opened_door().is_some() {
            return self.leave_door(lead);
        }
        let expired = owner
            .collaboration
            .as_mut()
            .and_then(|shared| shared.meetings.current.take())
            .is_some_and(|meeting| meeting.dismissed.is_some_and(|dismissed| dismissed.expired));
        if expired {
            owner.expire_meeting(lead, stamp)?;
        }
        self.take_reports((MemberId::LEAD, lead), Step::default(), stamp)
    }
}
