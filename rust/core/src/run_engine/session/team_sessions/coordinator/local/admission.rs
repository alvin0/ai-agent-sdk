//! A local spawn reserves the identity, commits initial delivery, then
//! publishes the work which that commit made runnable.
use super::super::super::batch_refusals::Refusal;
use super::{
    AdmissionKind, Fault, ManagedFault, MemberId, RosterFault, SpawnRequest, Stamp, Status, TeamRun, WireFault, Worker,
    launch, member_id,
};
use serde::Serialize;

/// A failed delivery can still have timeline events to publish.
#[derive(Serialize)]
#[serde(untagged)]
pub(in crate::run_engine::session::team_sessions) enum Opening<'a> {
    Admitted(Open<'a>),
    Rejected(Refusal),
}

/// All grants and wake effects from admitting one member.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Open<'a> {
    member: MemberId,
    ready: Vec<MemberId>,
    launch: launch::Launch,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<MemberId>,
    instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_scope: Option<super::super::roles::Scope>,
    worker: &'a Worker,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<Box<serde_json::value::RawValue>>,
}

impl TeamRun {
    /// Admit an application request before invoking the host factory.
    pub(in crate::run_engine::session::team_sessions) fn open_worker(
        &mut self,
        request: SpawnRequest,
        stamp: Stamp,
        [intercept, running]: [bool; 2],
    ) -> Result<Opening<'_>, ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if intercept {
            managed.use_host_sender();
        }
        let lead = self
            .sessions
            .get(&MemberId::LEAD)
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let (registration, session, initial, tool_scope) = managed.local_worker(request, stamp.at.clone(), lead)?;
        let instructions = managed.worker_instructions(&registration)?;
        let context = registration.context();
        let id = managed.members.admit(registration, AdmissionKind::Direct)?;
        let member = member_id(id)?;
        managed.attach_worker(
            (member, id),
            (&stamp.at, Some(context)),
            running || lead.active.is_some() || managed.wakes_lead(),
        )?;
        if let Err(error) = managed.publish_task(member, initial) {
            return self.reject_delivery(member, &stamp, error).map(Opening::Rejected);
        }
        self.sessions.insert(member, Box::new(session));
        managed.timeline.start_spawn(member, Some(&stamp));
        if !managed.worker_factory_effects {
            managed.accept_spawn((member, id), Some(&stamp))?;
        }
        let ready = managed.ready(Some(&stamp))?;
        if !managed.worker_factory_effects {
            self.retire_overflow(&stamp)?;
        }
        let removed = std::mem::take(&mut self.removed);
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let timeline = managed.take_timeline()?;
        let worker = managed.members.worker(id).ok_or(RosterFault::UnknownWorker)?;
        Ok(Opening::Admitted(Open {
            launch: launch::Launch::new(
                managed.collaboration.is_some()
                    && managed.members.status(id) == Some(Status::Pending)
                    && !ready.contains(&member),
                managed.worker_factory_effects,
            ),
            member,
            ready,
            removed,
            instructions,
            tool_scope,
            worker,
            timeout_ms: managed.worker_timeout_ms,
            timeline,
        }))
    }
}

pub(in crate::run_engine::session::team_sessions) struct Reservation {
    pub(in crate::run_engine::session::team_sessions) member: MemberId,
    pub(in crate::run_engine::session::team_sessions) name: String,
    pub(in crate::run_engine::session::team_sessions) instructions: String,
    pub(in crate::run_engine::session::team_sessions) ready: Vec<MemberId>,
    pub(in crate::run_engine::session::team_sessions) removed: Vec<MemberId>,
}

impl Opening<'_> {
    pub(in crate::run_engine::session::team_sessions) fn into_reservation(self) -> Result<Reservation, ManagedFault> {
        match self {
            Self::Rejected(failure) => Err(failure.into_fault()),
            Self::Admitted(open) => Ok(Reservation {
                member: open.member,
                name: open.worker.registration.name().into(),
                instructions: open.instructions,
                ready: open.ready,
                removed: open.removed,
            }),
        }
    }
}
