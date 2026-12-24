//! Reserve closing before admitting new work, then detach cancelled addresses after teardown.
use super::super::{Status, worker_id};
use super::{Coordinator, Fault, JsonSession, ManagedFault, MemberId, WireFault};
use std::collections::BTreeMap;

impl Coordinator {
    pub(super) fn reserve_lead_cancellations(
        &mut self,
        setups: &mut super::super::super::worker_setup::Setups,
        targets: &[MemberId],
    ) -> Result<(), ManagedFault> {
        for &target in targets {
            setups.cancel(target);
            let worker = worker_id(target)?;
            if self.members.begin_close(worker)? == Status::Pending {
                self.members.close(worker)?;
                self.timeline.detach(target);
                self.progress_driver.activity.remove(target);
            }
        }
        Ok(())
    }

    pub(super) fn accept_lead_cancellations(
        &mut self,
        sessions: &BTreeMap<MemberId, JsonSession>,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let active = self
            .lead_join
            .active
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let active_session = |target| sessions.get(target).is_some_and(|session| session.active.is_some());
        if active.cancelling.iter().any(active_session) {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let cancelling = std::mem::take(&mut active.cancelling);
        for &target in &cancelling {
            let worker = worker_id(target)?;
            if self.members.status(worker) != Some(Status::Closed) {
                self.members.close(worker)?;
            }
            self.members.remove(worker)?;
            self.timeline.detach(target);
            self.lead_received.detach(worker);
            self.progress_driver.activity.remove(target);
        }
        Ok(cancelling)
    }
}

impl Coordinator {
    pub(super) fn begin_join_cancel(
        &mut self,
        setups: &mut super::super::super::worker_setup::Setups,
        stamp: &super::super::Stamp,
        (timeout, error): (bool, Option<String>),
    ) -> Result<String, ManagedFault> {
        let active = self
            .lead_join
            .active
            .as_ref()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if timeout && (self.collaboration.is_none() || active.timed_out || !active.returned) {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        let returned = active.returned;
        let targets = self
            .members
            .open_ids()
            .map(super::member_id)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|member| {
                if self.collaboration.is_some() {
                    !timeout || self.pending(*member)
                } else {
                    active.admitted.contains(member) && self.pending(*member)
                }
            })
            .collect::<Vec<_>>();
        self.reserve_lead_cancellations(setups, &targets)?;
        if targets.is_empty() {
            if !timeout {
                self.lead_join.active = None;
            }
        } else if let Some(active) = &mut self.lead_join.active {
            active.timed_out = timeout;
            active.cancelling.clone_from(&targets);
        }
        if !timeout {
            self.finish_progress(
                stamp,
                if returned {
                    super::Stop::Aborted
                } else {
                    super::Stop::RunEnded
                },
            );
        }
        self.lead_wake_pending = false;
        self.publish_join_end((targets, None), false, error)
    }
}

impl super::JsonTeamSessions {
    pub(super) fn finish_join_cancel(&mut self) -> Result<String, ManagedFault> {
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let removed = managed.accept_lead_cancellations(&self.0.sessions)?;
        if managed.lead_join.active.as_ref().is_some_and(|a| a.timed_out) {
            let lead = self
                .0
                .sessions
                .get_mut(&MemberId::LEAD)
                .ok_or(WireFault::Run(Fault::CompletionOrder))?;
            lead.inject_message(super::Message {
                role: "user".into(),
                content: vec![super::content(
                    concat!(
                        "Collaboration join deadline expired. Active members, including pending workers, ",
                        "were cancelled; read task_list and report unfinished work explicitly.",
                    )
                    .into(),
                )],
                extra: super::ExtraFields::from_iter([
                    (
                        "source".into(),
                        serde_json::json!({"kind":"app","producer":"managed-team"}),
                    ),
                    ("id".into(), serde_json::json!(managed.identity.allocate()?)),
                ]),
            })?;
        } else {
            managed.lead_join.active = None;
        }
        let ready = managed.ready(None)?;
        let output = managed.publish_join_end((ready, Some(&removed)), false, None)?;
        for member in removed {
            self.0.forget_cancelled(member);
        }
        Ok(output)
    }
}
