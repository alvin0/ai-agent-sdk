//! Managed roster admission and local lead notices.
pub(super) mod batch;
mod caller_mail;
pub(super) mod closing;
mod collaboration;
mod configuration;
mod delivery;
mod dependencies;
mod direct_delivery;
mod disclosure;
mod faults;
pub(super) mod followups;
mod host_outcomes;
mod host_waits;
mod hosted_peers;
mod identity;
mod input_queue;
mod lead_join;
mod linked_delivery;
mod linked_transport;
mod local;
mod local_mail;
mod member_view;
mod memory;
mod messages;
mod model_input;
mod progress_delivery;
pub(super) mod public_tools;
mod push_batches;
mod received;
pub(super) mod redirects;
mod report_delivery;
mod retained_result;
mod retention;
mod roles;
mod settlement;
mod wait_tools;
mod worker_setup;

use super::{
    JsonSession, MemberId, TeamRun,
    mailbox::Staged,
    timeline::{MemberIdentity, Role, Timeline},
};
use crate::{
    model::{ExtraFields, Message},
    run_engine::{
        Fault,
        session::{
            SessionConfig, Stamp,
            managed_members::{Generation, ManagedMembers, Registration, ScopePolicy, WorkerTerminal},
            managed_queue::{AdmissionKind, Fault as RosterFault, Status, WorkerId},
            managed_request::{Context, Limits as RequestLimits},
        },
        wire::{WireFault, decode, encode},
    },
    team::{
        managed_catalog::{self, Catalog, Schema},
        managed_prompt,
        settlement_queue::{SettlementId, SettlementQueue},
    },
};
pub(super) use configuration::WorkerGuards;
use delivery::DeliveryLimits;
pub use faults::ManagedFault;
use identity::{TeamIdentity, content};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkerAdmission {
    registration: Registration,
    session: SessionConfig,
    #[serde(default)]
    kind: AdmissionKind,
}

#[derive(Serialize)]
struct Admission {
    member: MemberId,
    instructions: String,
    ready: Vec<MemberId>,
}

pub(super) struct Close {
    pub(super) previous: Status,
    pub(super) ready: Vec<MemberId>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HostAdmission {
    pub(super) name: String,
    pub(super) member: MemberId,
    pub(super) instructions: String,
    pub(super) agent_id: String,
    pub(super) conversation_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tool_scope: Option<roles::Scope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) timeout_ms: Option<u32>,
}

pub(super) struct Coordinator {
    pub(super) forum: Option<Box<crate::team::forum::Board>>,
    pub(super) memory: Option<Box<crate::team::memory::Memory>>,
    lead_name: String,
    lead_agent_id: String,
    lead_description: Option<String>,
    lead_only_tools: std::collections::BTreeSet<String>,
    lead_conversation_id: Option<String>,
    last_lead_outcome: Option<WorkerTerminal>,
    lead_outcome_override: Option<crate::run_engine::session::host_member_outcome::HostOutcome>,
    members: ManagedMembers,
    notices: SettlementQueue,
    caller_mail: Option<caller_mail::Mail>,
    collaboration: Option<collaboration::Shared>,
    lead_received: received::Received,
    lead_driven: std::collections::BTreeSet<MemberId>,
    /// Workers whose active run was started by a message.
    woken: std::collections::BTreeSet<MemberId>,
    worker_received: std::collections::BTreeMap<MemberId, received::Received>,
    identity: TeamIdentity,
    message_byte_limit: u32,
    dependency_report_bytes: usize,
    mailbox: super::mailbox::Mailbox,
    hosted: hosted_peers::HostedPeers,
    host_waits: host_waits::HostWaits,
    linked_sends: linked_delivery::Sends<super::mailbox::Reservation>,
    delivery: DeliveryLimits,
    worker_tools: managed_prompt::Tools,
    pub(super) worker_timeout_ms: Option<u32>,
    template: Box<SessionConfig>,
    request_limits: RequestLimits,
    roles: super::roles::Roles,
    default_spawn_context: Context,
    deny_spawn: bool,
    deny_child_spawn: bool,
    worker_uses_lead_tools: bool,
    next_address: u64,
    max_retained_workers: usize,
    catalog: std::sync::Arc<Catalog>,
    catalog_disclosed: bool,
    pub(super) model_tool_surface: managed_catalog::Surface,
    protected_workers: bool,
    push_batches: push_batches::PushBatches,
    disclose_guidance: bool,
    progress: bool,
    progress_driver: progress_delivery::Driver,
    pub(super) timeline: Timeline,
    closing: bool,
    lead_wake_pending: bool,
    model_inputs: input_queue::InputQueue<model_input::Task>,
    redirects: redirects::Redirects,
    automatic_lead: bool,
    spawn_timeout_ms: Option<u32>,
    worker_factory_effects: bool,
    live_settlement: bool,
    wake_on_settlement: bool,
    lead_join: lead_join::Invocations,
}

impl TeamRun {
    pub(super) fn admit_worker(&mut self, input: &str) -> Result<String, ManagedFault> {
        let WorkerAdmission {
            registration,
            session,
            kind,
        } = decode(input)?;
        crate::team::validate_member_name(registration.name(), "worker name").map_err(|fault| {
            ManagedFault::Roster {
                code: "TEAM_INVALID_WORKER",
                message: fault.message,
            }
        })?;
        let lead_running = self
            .sessions
            .get(&MemberId::LEAD)
            .is_some_and(|lead| lead.active.is_some());
        let mut session = JsonSession::from_config(session)?;
        session.observe_team();
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if managed.lead_name == registration.name() {
            return Err(RosterFault::Duplicate(registration.name().to_owned()).into());
        }
        let initial = managed.prepare_task(&mut session, &registration)?;
        managed.mailbox.check_admission([&initial])?;
        let attached_at = session.config.initialized_at.clone().unwrap_or_default();
        let instructions = managed_prompt::worker(
            registration.name(),
            registration.writes(),
            managed.worker_tools,
            managed.model_tool_surface,
        );
        if managed.closing {
            return Err(WireFault::Run(Fault::Finished).into());
        }
        let worker = managed.members.admit(registration, kind)?;
        let member = member_id(worker)?;
        managed.publish_task(initial)?;
        managed.attach_worker((member, worker), (&attached_at, None), lead_running)?;
        self.sessions.insert(member, session);
        let ready = managed.ready(None)?;
        Ok(encode(&Admission {
            member,
            ready,
            instructions,
        })?)
    }

    pub(super) fn publish_workers(&self) -> Result<String, ManagedFault> {
        let managed = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let workers = managed.members.workers().collect::<Vec<_>>();
        Ok(encode(&workers)?)
    }

    pub(super) fn detach_worker(&mut self, member: MemberId) -> Result<(), ManagedFault> {
        if let Some(managed) = self.managed.as_mut() {
            managed.members.remove(worker_id(member)?)?;
        }
        self.release_address(member)
    }

    fn release_address(&mut self, member: MemberId) -> Result<(), ManagedFault> {
        if let Some(managed) = self.managed.as_mut() {
            managed.lead_received.detach(worker_id(member)?);
            managed.lead_driven.remove(&member);
            managed.woken.remove(&member);
            managed.model_inputs.remove(member);
            managed.redirects.remove(member);
            managed.worker_received.remove(&member);
            managed.timeline.detach(member);
        }
        self.latest_report.remove(&member);
        Ok(())
    }

    pub(super) fn read_result(&mut self, member: MemberId, for_lead: bool) -> Result<String, ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        let result = managed.members.result(worker);
        if for_lead && result.is_some() {
            let settlement = managed
                .members
                .settlement_id(worker)
                .ok_or(RosterFault::UnknownWorker)?;
            managed.notices.claim(settlement);
            managed.lead_received.insert(settlement).map_err(WireFault::Run)?;
        }
        Ok(encode(&result)?)
    }
}

impl Coordinator {
    pub(super) fn live_settlement(&self) -> bool {
        self.live_settlement
    }

    pub(super) fn shutdown_effects(&self) -> (bool, bool) {
        (self.progress, self.worker_factory_effects)
    }

    pub(super) fn observation_capacity(&self) -> (usize, usize) {
        self.members.observed_capacity()
    }

    pub(super) fn lead_sender(&self) -> String {
        self.lead_name.clone()
    }

    pub(super) fn model_tools(&self, member: MemberId) -> impl Iterator<Item = &Schema> {
        let commissioned = worker_id(member)
            .ok()
            .is_some_and(|id| self.members.has_dependencies(id));
        self.catalog
            .to_model(self.tool_access(member), commissioned, self.memory_allowed(member))
    }

    pub(super) fn tool_access(&self, member: MemberId) -> managed_catalog::Access {
        if member == MemberId::LEAD {
            managed_catalog::Access::Lead {
                disclosed: self.catalog_disclosed,
            }
        } else {
            match self.member_tool_access(member) {
                managed_prompt::Tools::Disabled => managed_catalog::Access::Disabled,
                managed_prompt::Tools::Reporting => managed_catalog::Access::Reporting,
                managed_prompt::Tools::Full => managed_catalog::Access::Full,
            }
        }
    }

    fn prepare_task(&mut self, session: &mut JsonSession, registration: &Registration) -> Result<Staged, ManagedFault> {
        let task = registration.task();
        let bytes = u64::try_from(crate::js_json_utf16::text_size(task).1).unwrap_or(u64::MAX);
        if crate::provider_http::policy::js_trim(task).is_empty() || bytes > self.request_limits.task {
            let message = if bytes > self.request_limits.task {
                format!("worker task must not exceed {} bytes", self.request_limits.task)
            } else {
                "worker task must be a non-empty string".into()
            };
            return Err(ManagedFault::Roster {
                code: "TEAM_INVALID_TASK",
                message,
            });
        }

        if let Some(memory) = &mut session.memory {
            let objective = Message {
                role: "user".into(),
                content: vec![content(task.to_owned())],
                extra: ExtraFields::default(),
            };
            let at = session
                .config
                .initialized_at
                .as_deref()
                .ok_or(WireFault::Run(Fault::InvalidMemory))?;
            memory.write(|memory| memory.capture_once(&objective, at).map(|_| ()).map_err(WireFault::Run))?;
        }
        let at = session.config.initialized_at.as_deref().unwrap_or_default();
        let (name, agent, _) = registration.identity();
        self.frame_task((name, agent), task, at)?
            .stage(|message| session.inject_message(message).map(|_| ()))
            .map_err(Into::into)
    }

    fn ready(&mut self, stamp: Option<&Stamp>) -> Result<Vec<MemberId>, ManagedFault> {
        if self.closing {
            return Ok(Vec::new());
        }
        let ready = self
            .members
            .ready()?
            .into_iter()
            .map(member_id)
            .collect::<Result<Vec<_>, _>>()?;
        for &member in &ready {
            self.timeline.start_spawn(member, stamp, self.worker_factory_effects);
        }
        Ok(ready)
    }
}

fn member_id(worker: WorkerId) -> Result<MemberId, ManagedFault> {
    worker
        .value()
        .checked_add(1)
        .map(MemberId)
        .ok_or(WireFault::Run(Fault::IdExhausted).into())
}

pub(super) fn worker_id(member: MemberId) -> Result<WorkerId, ManagedFault> {
    member
        .0
        .checked_sub(1)
        .map(WorkerId::from_slot)
        .ok_or(WireFault::Run(Fault::CompletionOrder).into())
}
