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
    pub(in crate::run_engine::session::team_sessions) refusal: Option<(String, String)>,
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
    ) -> Result<Vec<BatchMember>, ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        managed.check_batch_admission()?;
        // Whether the batch fits is known before anybody looks at its tasks.
        managed.members.check_batch(batch.tasks.len())?;
        let (registrations, workers, identities) = managed.plan_batch(batch, stamp, lead)?;
        let contexts = registrations
            .iter()
            .map(|registration| registration.context())
            .collect::<Vec<_>>();
        let ids = managed.members.admit_ready_batch(registrations)?;
        let mut addresses = Vec::with_capacity(ids.len());
        for (
            ((id, coverage_id), (session, initial, (name, instructions, agent_id, conversation_id), tool_scope)),
            context,
        ) in ids.into_iter().zip(identities).zip(workers).zip(contexts)
        {
            let member = member_id(id)?;
            // Roster admission is atomic, but delivery of each initial message is independent.
            if let Err(error) = initial.and_then(|task| managed.publish_task(member, task)) {
                let message = delivery_failure(error)?;
                managed.members.close(id)?;
                managed.members.discard(id)?;
                addresses.push(BatchMember {
                    member,
                    coverage_id,
                    refusal: Some((name, message)),
                });
                continue;
            }
            managed.attach_worker((member, id), (&stamp.at, Some(context)), lead.active.is_some())?;
            managed.lead_join.record(member);
            self.sessions.insert(member, Box::new(session));
            self.admissions.push(HostAdmission {
                name,
                member,
                instructions,
                agent_id,
                conversation_id,
                tool_scope,
                timeout_ms: managed.worker_timeout_ms,
            });
            addresses.push(BatchMember {
                member,
                coverage_id,
                refusal: None,
            });
        }
        self.newly_ready.extend(managed.ready(Some(stamp))?);
        // The team accepts a queued worker now. The others count when their setup has ended.
        managed.catalog_disclosed |= addresses.iter().any(|row| managed.queued(row.member));
        self.retire_overflow(stamp)?;
        Ok(addresses)
    }
}

fn delivery_failure(error: ManagedFault) -> Result<String, ManagedFault> {
    match error {
        ManagedFault::Argument {
            code: "TEAM_MESSAGE_LIMIT",
            message,
        }
        | ManagedFault::Roster {
            code: "TEAM_MAILBOX_LIMIT",
            message,
        } => Ok(message),
        other => Err(other),
    }
}

fn validate_coverage_ids(identities: &[String]) -> Result<(), ManagedFault> {
    check_ids(identities.iter().map(String::as_str)).map_err(|fault: Invalid| ManagedFault::Argument {
        code: "TEAM_DUPLICATE_BATCH_ITEM",
        message: fault.message(),
    })
}

impl super::Coordinator {
    pub(super) fn report_coverage(
        &mut self,
        lead: &mut JsonSession,
        coverage: super::push_batches::Coverage,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        let report = encode(&serde_json::json!({"coverage":coverage}))?;
        let notice = self
            .identity
            .unframed_notice(format!("Managed batch settlement: {report}"))?;
        lead.inject_message(notice)?;
        self.lead_run.owed |= lead.active.is_none() && (self.lead_join.runs() || !self.lead_driven.is_empty());
        self.timeline
            .notice((Vec::new(), super::super::timeline::NoticeRoute::Injection), stamp);
        Ok(())
    }

    fn check_batch_names(&self, registrations: &[super::Registration]) -> Result<(), ManagedFault> {
        let mut names = BTreeSet::new();
        for name in registrations.iter().map(|registration| registration.identity().0) {
            self.check_free(name)?;
            if !names.insert(name) {
                return Err(crate::run_engine::session::managed_queue::Fault::BatchDuplicate(name.into()).into());
            }
        }
        Ok(())
    }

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

impl TeamRun {
    /// Tell the lead about its batch when the last worker of it has settled. The notice about the worker
    /// itself comes first.
    pub(super) fn deliver_batch_coverage(
        &mut self,
        worker: MemberId,
        ended: Option<(Status, bool)>,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let Some((status, usable)) = ended.filter(|_| !owner.closing) else {
            return Ok(());
        };
        if let Some(coverage) = owner.push_batches.settle(worker, status, usable)? {
            let lead = self
                .sessions
                .get_mut(&MemberId::LEAD)
                .ok_or(WireFault::Run(Fault::InvalidConfig))?;
            owner.report_coverage(lead, coverage, stamp)?;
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

type WorkerPlan = (
    JsonSession,
    Result<super::Staged, ManagedFault>,
    (String, String, String, String),
    Option<super::roles::Scope>,
);
type Plans = (Vec<super::Registration>, Vec<WorkerPlan>, Vec<String>);
impl super::Coordinator {
    fn plan_batch(&mut self, batch: SpawnBatch, stamp: &Stamp, lead: &JsonSession) -> Result<Plans, ManagedFault> {
        let reserved = batch
            .tasks
            .iter()
            .filter_map(|item| item.request.name.clone())
            .collect::<BTreeSet<_>>();
        let mut identities = Vec::with_capacity(batch.tasks.len());
        let mut registrations = Vec::with_capacity(batch.tasks.len());
        let mut workers = Vec::with_capacity(batch.tasks.len());
        for item in batch.tasks {
            let name = self.worker_name(item.request.name.as_deref(), |name| reserved.contains(name))?;
            let (request, coverage_id) = item.into_request(&name);
            let (registration, session, initial, slots) =
                self.local_worker_named(request, (name, stamp.at.clone()), lead)?;
            let facts = self.batch_worker_facts(&registration)?;
            registrations.push(registration);
            workers.push((session, initial, facts, slots));
            identities.push(coverage_id);
        }
        self.check_batch_names(&registrations)?;
        validate_coverage_ids(&identities)?;
        let targets = registrations.iter().map(|row| row.identity().0).collect::<Vec<_>>();
        let guidance = self.disclose_guidance.then(|| model_guidance(self.progress));
        crate::team::check_batch_payload(&targets, &identities, guidance).map_err(|reason| ManagedFault::Argument {
            code: "TEAM_BATCH_LIMIT",
            message: reason.into(),
        })?;
        Ok((registrations, workers, identities))
    }
}
