//! Admit a validated independent batch with one roster transaction.
use super::super::batch_input::{Invalid, SpawnBatch, check_ids};
use super::{
    Fault, HostAdmission, JsonSession, ManagedFault, MemberId, Stamp, Status, TeamRun, WireFault, encode,
    local::model_guidance, member_id,
};
use std::collections::BTreeSet;

pub(in crate::run_engine::session::team_sessions) struct BatchMember {
    pub(in crate::run_engine::session::team_sessions) member: MemberId,
    pub(in crate::run_engine::session::team_sessions) coverage_id: String,
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn register_push(
        &mut self,
        members: &[BatchMember],
        retained: Option<&[(Status, bool)]>,
    ) -> Result<(), ManagedFault> {
        self.managed
            .as_mut()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .push_batches
            .register(members, retained)
    }

    /// A call waits for these workers until it returns, stops or fails.
    pub(in crate::run_engine::session::team_sessions) fn join_workers(&mut self, members: &[MemberId], waiting: bool) {
        if let Some(owner) = &mut self.managed {
            if waiting {
                owner.push_batches.join(members.iter().copied());
            } else {
                owner.push_batches.leave(members);
            }
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn abandon_wait(
        &mut self,
        sender: MemberId,
        wait: super::super::waits::Request,
    ) {
        if wait.batch.is_some() {
            self.join_workers(&wait.targets, false);
        }
        self.release_wait_reports(sender, wait.receipts);
    }

    pub(in crate::run_engine::session::team_sessions) fn spawn_batch_from_model(
        &mut self,
        lead: &JsonSession,
        batch: SpawnBatch,
        stamp: &Stamp,
    ) -> Result<(Vec<BatchMember>, Option<&'static str>), ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        managed.check_batch_admission()?;
        let reserved = batch
            .tasks
            .iter()
            .filter_map(|item| item.request.name.clone())
            .collect::<BTreeSet<_>>();
        let mut identities = Vec::with_capacity(batch.tasks.len());
        let mut registrations = Vec::with_capacity(batch.tasks.len());
        let mut workers = Vec::with_capacity(batch.tasks.len());
        for item in batch.tasks {
            let name = managed.worker_name(item.request.name.as_deref(), |name| reserved.contains(name))?;
            let (request, coverage_id) = item.into_request(&name);
            let (registration, session, initial, slots) =
                managed.local_worker_named(request, (name, stamp.at.clone()), lead)?;
            let facts = managed.batch_worker_facts(&registration)?;
            registrations.push(registration);
            workers.push((session, initial, facts, slots));
            identities.push(coverage_id);
        }
        validate_coverage_ids(&identities)?;
        let contexts = registrations
            .iter()
            .map(|registration| registration.context())
            .collect::<Vec<_>>();
        managed
            .mailbox
            .check_admission(workers.iter().map(|(_, task, _, _)| task))?;
        let ids = managed.members.admit_ready_batch(registrations)?;
        let mut addresses = Vec::with_capacity(ids.len());
        for (
            ((id, coverage_id), (session, initial, (name, instructions, agent_id, conversation_id), tool_scope)),
            context,
        ) in ids.into_iter().zip(identities).zip(workers).zip(contexts)
        {
            let member = member_id(id)?;
            managed.publish_task(initial)?;
            managed.attach_worker(
                (member, id),
                (&stamp.at, Some((context, stamp.monotonic_ms))),
                lead.active.is_some(),
            )?;
            self.sessions.insert(member, session);
            self.admissions.push(HostAdmission {
                name,
                member,
                instructions,
                agent_id,
                conversation_id,
                tool_scope,
                timeout_ms: managed.worker_timeout_ms,
            });
            addresses.push(BatchMember { member, coverage_id });
        }
        self.newly_ready.extend(managed.ready(Some(stamp))?);
        let disclose = !managed.worker_factory_effects && std::mem::take(&mut managed.disclose_guidance);
        let guidance = disclose.then(|| model_guidance(managed.progress));
        self.retire_overflow()?;
        Ok((addresses, guidance))
    }
}

fn validate_coverage_ids(identities: &[String]) -> Result<(), ManagedFault> {
    check_ids(identities.iter().map(String::as_str)).map_err(|fault: Invalid| ManagedFault::Argument {
        code: "TEAM_DUPLICATE_BATCH_ITEM",
        message: fault.message(),
    })
}

impl super::Coordinator {
    fn batch_worker_facts(
        &self,
        registration: &super::Registration,
    ) -> Result<(String, String, String, String), ManagedFault> {
        let (name, agent, conversation) = registration.identity();
        Ok((
            name.to_owned(),
            self.worker_instructions(registration)?,
            agent.to_owned(),
            conversation.to_owned(),
        ))
    }

    fn check_batch_admission(&self) -> Result<(), ManagedFault> {
        if self.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        if self.deny_spawn {
            return Err(ManagedFault::Roster {
                code: "TEAM_DEPTH_LIMIT",
                message: "managed agent delegation depth limit reached".into(),
            });
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn batch_usable(
        &self,
        member: MemberId,
    ) -> Result<bool, ManagedFault> {
        Ok(self.members.batch_usable(super::worker_id(member)?))
    }

    pub(in crate::run_engine::session::team_sessions) fn batch_coverage_status(
        &self,
        member: MemberId,
    ) -> Result<(Status, bool), ManagedFault> {
        if self.push_batches.forgot_failure(member) {
            return Ok((Status::Failed, false));
        }
        let worker = super::worker_id(member)?;
        let status = self.members.status(worker).unwrap_or(Status::Closed);
        Ok((status, status == Status::Completed && self.members.batch_usable(worker)))
    }

    pub(in crate::run_engine::session::team_sessions) fn batch_wait_budget(&self) -> Option<u32> {
        self.delivery.wait_timeout_ms
    }

    pub(in crate::run_engine::session::team_sessions) fn batch_status(
        &self,
        member: MemberId,
    ) -> Result<(String, Status, Vec<String>), ManagedFault> {
        let (name, status, warnings) = self.members.batch_admission_view(super::worker_id(member)?)?;
        let warnings = if status == Status::Pending {
            Vec::new()
        } else {
            crate::team::compact_worker_warnings(warnings.iter().map(String::as_str))
        };
        Ok((name.into(), status, warnings))
    }
}

impl super::Coordinator {
    pub(super) fn deliver_batch_coverage(
        &mut self,
        lead: &mut JsonSession,
        worker: MemberId,
        (status, stamp): (Status, Option<&Stamp>),
    ) -> Result<(), ManagedFault> {
        if self.closing || !self.push_batches.contains(worker) {
            return Ok(());
        }
        let usable = status == Status::Completed && self.batch_usable(worker)?;
        if let Some(coverage) = self.push_batches.settle(worker, status, usable)? {
            let report = encode(&serde_json::json!({"coverage":coverage}))?;
            lead.inject_message(
                self.identity
                    .unframed_notice(format!("Managed batch settlement: {report}"))?,
            )?;
            self.timeline
                .notice((Vec::new(), super::super::timeline::NoticeRoute::Injection), stamp);
        }
        Ok(())
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn initially_ready_for(
        &self,
        batch: &super::super::batch_tool::Batch,
    ) -> Vec<MemberId> {
        if !self.managed.as_ref().is_some_and(|owner| owner.worker_factory_effects) {
            return Vec::new();
        }
        let cohort = batch.targets().into_iter().collect::<BTreeSet<_>>();
        self.newly_ready
            .iter()
            .copied()
            .filter(|id| cohort.contains(id))
            .collect()
    }
}
