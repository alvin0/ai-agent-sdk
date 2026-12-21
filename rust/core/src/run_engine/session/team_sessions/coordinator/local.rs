//! Admit a worker using the retained team session template.
use super::{
    Coordinator, HostAdmission, JsonSession, ManagedFault, MemberId, MemberIdentity, Role, Staged, Stamp, TeamRun,
    WorkerId, member_id,
};
use crate::run_engine::{
    Fault,
    session::{
        managed_members::{Registration, Worker},
        managed_queue::{AdmissionKind, Fault as RosterFault, Status},
        managed_request::{Context, SpawnRequest},
    },
    wire::{WireFault, decode, encode},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SpawnLocal {
    request: SpawnRequest,
    stamp: Stamp,
    #[serde(default)]
    aborted: bool,
    #[serde(default)]
    intercept: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Open<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    delivery: Option<super::super::mailbox::Receipt<'a>>,
    member: MemberId,
    ready: Vec<MemberId>,
    launch: launch::Launch,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<MemberId>,
    instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_scope: Option<super::roles::Scope>,
    worker: &'a Worker,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<Box<serde_json::value::RawValue>>,
}

mod launch;
mod view;

impl SpawnLocal {
    fn admit(input: &str) -> Result<(SpawnRequest, Stamp, bool), ManagedFault> {
        let SpawnLocal {
            request,
            stamp,
            aborted,
            intercept,
        } = decode(input)?;
        if aborted {
            return Err(ManagedFault::Argument {
                code: "TEAM_SPAWN_ABORTED",
                message: "Worker admission aborted".into(),
            });
        }
        Ok((request, stamp, intercept))
    }
}

impl super::super::JsonTeamSessions {
    pub fn spawn_local(&mut self, input: &str) -> Result<String, ManagedFault> {
        match self.0.spawn_local(input) {
            Ok(output) => Ok(output),
            Err(error) => self.0.publish_spawn_refusal(input, error),
        }
    }

    pub fn timeline_snapshot(&self, input: &str) -> Result<String, ManagedFault> {
        let stamp = decode(input)?;
        self.0
            .managed
            .as_ref()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .timeline_snapshot(&stamp)
    }

    pub fn worker_at(&self, address: &str) -> Result<String, ManagedFault> {
        self.0.worker_at(address)
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn spawn_from_model(
        &mut self,
        lead: &JsonSession,
        request: SpawnRequest,
        stamp: &Stamp,
    ) -> Result<(Value, MemberId), ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let (registration, session, initial, tool_scope) = managed.local_worker(request, stamp.at.clone(), lead)?;
        managed.mailbox.check_admission([&initial])?;
        let (name, agent, conversation) = registration.identity();
        let instructions = managed.worker_instructions(&registration)?;
        let mut result =
            serde_json::Map::from_iter([("target".into(), json!(name)), ("status".into(), json!("running"))]);
        let (name, agent_id, conversation_id) = (name.to_owned(), agent.to_owned(), conversation.to_owned());
        let context = registration.context();
        let id = managed.members.admit(registration, AdmissionKind::Direct)?;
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
        self.newly_ready.extend(managed.ready(Some(stamp))?);
        let result = if matches!(
            managed.model_tool_surface,
            crate::team::managed_catalog::Surface::Legacy
        ) {
            let worker = managed.members.worker(id).ok_or(RosterFault::UnknownWorker)?;
            serde_json::to_value(worker).map_err(WireFault::Output)?
        } else {
            if !managed.worker_factory_effects && std::mem::take(&mut managed.disclose_guidance) {
                result.insert("guidance".into(), json!(model_guidance(managed.progress)));
            }
            Value::Object(result)
        };
        self.retire_overflow()?;
        Ok((result, member))
    }

    pub(in crate::run_engine) fn spawn_local(&mut self, input: &str) -> Result<String, ManagedFault> {
        let (request, stamp, intercept) = SpawnLocal::admit(input)?;
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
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
            (&stamp.at, Some((context, stamp.monotonic_ms))),
            lead.active.is_some(),
        )?;
        if intercept {
            self.deliveries.insert(member, initial);
        } else if let Err(error) = managed.publish_task(initial) {
            return self.reject_delivery(member, &stamp, error);
        }
        self.sessions.insert(member, session);
        managed
            .timeline
            .start_spawn(member, Some(&stamp), intercept || managed.worker_factory_effects);
        let ready = managed.ready(Some(&stamp))?;
        self.retire_overflow()?;
        let removed = std::mem::take(&mut self.removed);
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let timeline = managed.take_timeline()?;
        let worker = managed.members.worker(id).ok_or(RosterFault::UnknownWorker)?;
        Ok(encode(&Open {
            delivery: self.deliveries.get(&member).map(Staged::receipt),
            launch: launch::Launch::new(
                intercept,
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
        })?)
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn worker_generation(
        &self,
        member: MemberId,
    ) -> Option<super::Generation> {
        self.members.generation(super::worker_id(member).ok()?)
    }

    pub(super) fn attach_worker(
        &mut self,
        (member, id): (MemberId, WorkerId),
        (at, observation): (&str, Option<(Context, f64)>),
        lead_running: bool,
    ) -> Result<(), ManagedFault> {
        let (name, agent_id, conversation_id) = self.members.worker_identity(id).ok_or(RosterFault::UnknownWorker)?;
        self.catalog_disclosed |= !self.worker_factory_effects;
        self.lead_join.record(member);
        if lead_running {
            self.lead_driven.insert(member);
        }
        self.timeline.attach(
            member,
            MemberIdentity {
                name,
                agent_id,
                conversation_id: Some(conversation_id),
            },
            (Role::Peer, at),
        );
        if let Some((context, _)) = observation {
            self.timeline.reserve_spawn(member, context);
            if self.timeline.observing() {
                let view = self
                    .members
                    .worker(id)
                    .and_then(|worker| worker.member_view(false))
                    .ok_or(RosterFault::UnknownWorker)?;
                self.timeline
                    .worker_attached(serde_json::to_value(view).map_err(WireFault::Output)?);
            }
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn timeline_snapshot(
        &self,
        stamp: &Stamp,
    ) -> Result<String, ManagedFault> {
        Ok(self.timeline.snapshot(&self.identity.team_id, 0, stamp)?)
    }

    pub(in crate::run_engine::session::team_sessions) fn check_start(&self, member: MemberId) -> Result<(), Fault> {
        if self.closing {
            return Err(Fault::Finished);
        }
        if member == MemberId::LEAD {
            return Ok(());
        }
        let id = member
            .0
            .checked_sub(1)
            .map(WorkerId::from_slot)
            .ok_or(Fault::CompletionOrder)?;
        match self.members.status(id) {
            Some(crate::run_engine::session::managed_queue::Status::Running) => Ok(()),
            _ => Err(Fault::CompletionOrder),
        }
    }

    fn local_worker(
        &mut self,
        request: SpawnRequest,
        initialized_at: String,
        lead: &JsonSession,
    ) -> Result<(Registration, JsonSession, Staged, Option<super::roles::Scope>), ManagedFault> {
        if self.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        if self.deny_spawn {
            return Err(ManagedFault::Roster {
                code: "TEAM_DEPTH_LIMIT",
                message: "managed agent delegation depth limit reached".into(),
            });
        }
        let name = self.worker_name(request.name.as_deref(), |_| false)?;
        self.local_worker_named(request, (name, initialized_at), lead)
    }

    pub(super) fn local_worker_named(
        &mut self,
        request: SpawnRequest,
        (name, initialized_at): (String, String),
        lead: &JsonSession,
    ) -> Result<(Registration, JsonSession, Staged, Option<super::roles::Scope>), ManagedFault> {
        let role = self.resolve_role(request.role.as_deref())?;
        let request = self.spawn_context(request, role.as_ref())?.resolve(
            name,
            (
                self.default_spawn_context,
                role.as_ref().and_then(super::super::roles::Role::context),
            ),
            self.request_limits,
        )?;
        for dependency in &request.depends_on {
            let worker = self
                .members
                .lookup(dependency)
                .ok_or_else(|| RosterFault::UnknownDependency(dependency.clone()))?;
            if self.members.queued(worker) {
                return Err(RosterFault::UnknownDependency(dependency.clone()).into());
            }
        }
        let mut config = self.template.copy_for_worker(initialized_at);
        let commissioned = !request.depends_on.is_empty();
        self.install_scoped_worker_controls(&mut config, (role.as_ref(), commissioned));
        let mut session = JsonSession::from_config(config)?;
        let tool_scope = self.restrict_catalog(
            &mut session,
            (role.as_ref(), self.deny_child_spawn, self.worker_uses_lead_tools),
        );
        session.observe_team();
        if matches!(request.context, Context::Fork) {
            session.log.inherit_completed(&lead.log)?;
            session.history = session.log.messages().cloned().collect();
        }
        let conversation_id = self.identity.allocate()?;
        let registration = Registration::from_resolved(request, conversation_id);
        if let Some(host) = &mut session.lifecycle {
            host.worker = Some(crate::run_engine::lifecycle_hooks::session::Worker {
                agent_id: registration.identity().1.to_owned(),
                agent_type: registration.role().unwrap_or("worker").to_owned(),
                task: Some(registration.task().to_owned()),
            });
        }
        let initial = self.prepare_task(&mut session, &registration)?;
        Ok((registration, session, initial, tool_scope))
    }

    pub(super) fn worker_name(
        &mut self,
        requested: Option<&str>,
        reserved: impl Fn(&str) -> bool,
    ) -> Result<String, ManagedFault> {
        let occupied = |name: &str| self.lead_name == name || self.members.lookup(name).is_some();
        if let Some(name) = requested {
            return if occupied(name) {
                Err(RosterFault::Duplicate(name.into()).into())
            } else {
                Ok(name.into())
            };
        }
        loop {
            self.next_address = self
                .next_address
                .checked_add(1)
                .ok_or(WireFault::Run(Fault::IdExhausted))?;
            let candidate = format!("worker_{}", self.next_address);
            if !occupied(&candidate) && !reserved(&candidate) {
                return Ok(candidate);
            }
        }
    }
}

pub(super) use super::roles::model_guidance;

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn take_setup_guidance(
        &mut self,
    ) -> Result<Option<&'static str>, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let disclose = owner.catalog_disclosed && std::mem::take(&mut owner.disclose_guidance);
        Ok(disclose.then(|| model_guidance(owner.progress)))
    }

    pub(in crate::run_engine::session::team_sessions) fn single_spawn_setup(
        &self,
        effect: crate::run_engine::EffectId,
        worker: MemberId,
        admitted: crate::run_engine::ToolOutcome,
    ) -> Result<super::super::controls::LocalResult, ManagedFault> {
        use super::super::{
            controls::LocalResult,
            worker_setup::continuations::{Continuation, Spawn},
        };

        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if !owner.worker_factory_effects {
            return Ok(LocalResult::complete(admitted));
        }
        let legacy = matches!(owner.model_tool_surface, crate::team::managed_catalog::Surface::Legacy);
        let continuation = Continuation::Single {
            worker,
            admitted: Box::new(admitted),
            legacy,
        };
        Ok(LocalResult::Prepare(Spawn {
            effect,
            ready: vec![worker],
            continuation,
        }))
    }
}
