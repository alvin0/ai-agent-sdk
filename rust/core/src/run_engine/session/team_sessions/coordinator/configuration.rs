//! Admission configuration for a managed team.
use super::delivery::{DeliveryLimits, saturated};
use super::{
    Catalog, Context, Fault, ManagedFault, MemberId, MemberIdentity, Role, ScopePolicy, SessionConfig, Stamp, Timeline,
    WireFault, managed_catalog, managed_prompt,
};
use super::{Coordinator, JsonSession, ManagedMembers, TeamRun, decode, encode};
use crate::run_engine::protocol::ToolRegistration;
use serde::Deserialize;
use std::sync::Arc;

mod defaults;
mod guards;
use defaults::{
    default_dependency_limit, default_message_limit, default_pending_inputs, default_specialty_limit,
    default_task_limit, default_workers, enable_progress, fresh_context, spawn_default,
};
pub(in crate::run_engine::session::team_sessions) use guards::WorkerGuards;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    message_board: Option<crate::team::forum::Config>,
    memory: Option<crate::team::memory::Config>,
    pub(super) identity_seed: String,
    pub(super) team_id: String,
    pub(super) lead_name: String,
    pub(super) lead_agent_id: String,
    #[serde(default)]
    pub(super) custom_delivery: bool,
    pub(super) collaboration: Option<serde_json::Value>,
    lead_description: Option<String>,
    #[serde(default)]
    lead_only_tools: std::collections::BTreeSet<String>,
    pub(super) lead_conversation_id: Option<String>,
    pub(super) opened_at: Option<Stamp>,
    #[serde(default = "default_task_limit")]
    pub(super) max_task_bytes: u64,
    #[serde(default = "default_workers", deserialize_with = "saturated")]
    pub(super) max_workers: u32,
    pub(super) max_queued: Option<u32>,
    max_retained_workers: Option<u64>,
    #[serde(default = "default_dependency_limit")]
    max_dependency_report_bytes: u64,
    pub(super) worker_timeout_ms: Option<u32>,
    pub(super) spawn_timeout_ms: Option<u32>,
    #[serde(default)]
    worker_factory_effects: bool,
    #[serde(default)]
    live_settlement: bool,
    #[serde(default)]
    pub(super) delivery: DeliveryLimits,
    #[serde(default = "default_message_limit", deserialize_with = "saturated")]
    pub(super) message_byte_limit: u32,
    #[serde(default)]
    pub(super) require_worker_text: bool,
    pub(super) lead: SessionConfig,
    pub(super) worker_template: Option<Box<SessionConfig>>,
    #[serde(default)]
    pub(super) worker_uses_lead_tools: bool,
    #[serde(default)]
    missing_worker_guards: WorkerGuards,
    #[serde(default)]
    pub(super) delegation_mode: managed_prompt::Delegation,
    #[serde(default)]
    pub(super) manual_lead: bool,
    #[serde(default)]
    pub(super) worker_tools: managed_prompt::Tools,
    #[serde(default = "fresh_context", deserialize_with = "spawn_default")]
    pub(super) default_spawn_context: Option<Context>,
    #[serde(default)]
    roles: super::super::roles::Roles,
    #[serde(default = "default_specialty_limit")]
    pub(super) max_specialty_bytes: u64,
    #[serde(default = "default_pending_inputs")]
    max_pending_inputs: u64,
    #[serde(default)]
    pub(super) deny_spawn: bool,
    depth: Option<u64>,
    max_depth: Option<u64>,
    #[serde(default)]
    pub(super) write_scope_policy: ScopePolicy,
    #[serde(default)]
    pub(super) eager_catalog: bool,
    #[serde(default)]
    model_tool_surface: managed_catalog::Surface,
    #[serde(default)]
    pub(super) protected_workers: bool,
    #[serde(default = "enable_progress")]
    pub(super) progress: bool,
    #[serde(default)]
    progress_limits: super::super::progress::Limits,
    #[serde(default)]
    observe_progress: bool,
}

impl Config {
    fn depth_restricted(&self, child: bool) -> bool {
        self.depth.unwrap_or_default().saturating_add(u64::from(child)) >= self.max_depth.unwrap_or(1)
    }

    fn valid_depth(&self) -> bool {
        [self.depth, self.max_depth]
            .into_iter()
            .flatten()
            .all(|value| value <= 9_007_199_254_740_991)
    }
}

impl Config {
    /// Live worker options can gain a factory or a session override between
    /// admission and launch. Even an empty overlay needs a setup receipt.
    const fn needs_setup(&self) -> bool {
        self.worker_factory_effects || self.live_settlement
    }

    pub(super) fn validate(&self) -> Result<(), ManagedFault> {
        if !self.valid_depth()
            || !self.delivery.valid()
            || self.message_byte_limit == 0
            || self.identity_seed.len() != 32
            || self.team_id.is_empty()
            || self.lead_agent_id.is_empty()
            || self.max_task_bytes == 0
            || self.max_specialty_bytes == 0
            || !(4..=9_007_199_254_740_991).contains(&self.max_dependency_report_bytes)
            || !(1..=9_007_199_254_740_991).contains(&self.max_pending_inputs)
            || [self.worker_timeout_ms, self.spawn_timeout_ms]
                .into_iter()
                .flatten()
                .any(|ms| !(1..=2_147_483_647).contains(&ms))
            || self
                .max_retained_workers
                .is_some_and(|value| !(1..=9_007_199_254_740_991).contains(&value))
            || self.queue_capacity() > 1024
        {
            return Err(WireFault::Run(Fault::InvalidConfig).into());
        }
        if self.worker_uses_lead_tools {
            self.missing_worker_guards.check(&self.lead)?;
        }
        crate::team::validate_member_name(&self.lead_name, "lead name").map_err(|fault| ManagedFault::Roster {
            code: "TEAM_INVALID_LEAD",
            message: fault.message,
        })?;
        Ok(())
    }

    pub(super) fn prepare_tool_admission(&mut self, catalog: &Catalog) -> SessionConfig {
        let stamp = self.lead.initialized_at.clone().unwrap_or_default();
        let mut template = self
            .worker_template
            .take()
            .map_or_else(|| self.lead.copy_for_worker(stamp), |template| *template);
        if self.worker_uses_lead_tools {
            template.tools.clone_from(&self.lead.tools);
            template.managed_skill_tools.clone_from(&self.lead.managed_skill_tools);
        }
        install_controls(&mut template, catalog, worker_access(self.worker_tools));
        install_controls(
            &mut self.lead,
            catalog,
            managed_catalog::Access::Lead { disclosed: true },
        );
        template
    }

    pub(super) fn catalog(&self) -> Result<Arc<Catalog>, WireFault> {
        Catalog::shared(
            managed_catalog::Options {
                eager: self.eager_catalog,
                surface: self.model_tool_surface,
                wait_limits: managed_catalog::WaitLimits {
                    minimum: self
                        .delivery
                        .min_wait_timeout_ms
                        .min(self.delivery.wait_timeout_ms.unwrap_or(u32::MAX)),
                    timeout: self.delivery.wait_timeout_ms,
                },
                protected: self.protected_workers,
                allow_spawn: !self.deny_spawn,
                allow_batch: !self.deny_spawn,
                max_batch_items: self.max_batch_items(),
                progress: self.progress,
                makes_workers: self.worker_factory_effects,
            },
            self.roles.schema_fields(),
        )
        .map_err(WireFault::Output)
    }

    pub(super) fn timeline(&self) -> Timeline {
        let mut timeline = Timeline::new(self.opened_at.as_ref().map_or(0.0, |stamp| stamp.monotonic_ms));
        timeline.ancestry.depth = self.delivery.depth;
        timeline
            .ancestry
            .parent_team_id
            .clone_from(&self.delivery.parent_team_id);
        timeline.attach(
            MemberId::LEAD,
            MemberIdentity {
                name: &self.lead_name,
                agent_id: &self.lead_agent_id,
                conversation_id: self.lead_conversation_id.as_deref(),
            },
            (
                Role::Lead,
                self.opened_at.as_ref().map_or("", |stamp| stamp.at.as_str()),
            ),
        );
        timeline
    }

    pub(super) fn max_batch_items(&self) -> u16 {
        u16::try_from(self.max_workers.saturating_add(self.queue_capacity())).unwrap_or(u16::MAX)
    }

    pub(super) fn queue_capacity(&self) -> u32 {
        self.max_queued
            .unwrap_or_else(|| self.max_workers.saturating_mul(2).min(1024))
    }
}

use super::progress_delivery::Driver;

struct InitialTeam {
    forum: Option<Box<crate::team::forum::Board>>,
    memory: Option<Box<crate::team::memory::Memory>>,
    collaboration: Option<super::collaboration::Shared>,
    members: ManagedMembers,
    instructions: String,
    catalog: Arc<Catalog>,
    timeline: Timeline,
    progress_driver: Driver,
}

impl Config {
    fn open_board(
        &mut self,
        catalog: &mut Arc<Catalog>,
    ) -> Result<Option<Box<crate::team::forum::Board>>, ManagedFault> {
        let forum = self
            .message_board
            .take()
            .map(|config| config.open(&self.team_id))
            .transpose()
            .map_err(|message| ManagedFault::Argument {
                code: "TEAM_INVALID_BOARD",
                message: message.into(),
            })?;
        if forum.is_some() {
            Arc::make_mut(catalog).enable_forum();
        }
        Ok(forum)
    }
    fn initial(&mut self) -> Result<InitialTeam, ManagedFault> {
        self.validate_metadata()?;
        let worker_limit = usize::try_from(self.max_workers).unwrap_or(usize::MAX);
        let queue_limit = usize::try_from(self.queue_capacity()).unwrap_or(usize::MAX);
        let members = ManagedMembers::new(
            (worker_limit, queue_limit),
            self.require_worker_text,
            self.write_scope_policy,
        )?;
        let collaboration = self
            .collaboration
            .as_ref()
            .map(super::collaboration::Shared::new)
            .transpose()?;
        let mut instructions = managed_prompt::lead(
            (&self.team_id, &self.lead_name),
            self.delegation_mode,
            self.manual_lead,
            (self.model_tool_surface, self.deny_spawn, self.eager_catalog),
        );
        let mut catalog = self.catalog()?;
        if let Some(shared) = &collaboration {
            Arc::make_mut(&mut catalog)
                .collaborate(shared.limit)
                .map_err(WireFault::Output)?;
            let guidance =
                managed_prompt::collaborative_lead(self.delegation_mode, self.manual_lead, self.model_tool_surface);
            instructions = super::collaboration::instructions(&self.team_id, &self.lead_name, &guidance);
        }
        let memory = self
            .memory
            .take()
            .map(|config| config.open(&self.team_id, self.opened_at.as_ref().map_or("", |s| s.at.as_str())))
            .transpose()
            .map_err(|message| ManagedFault::Argument {
                code: "TEAM_INVALID_MEMORY",
                message: message.into(),
            })?;
        if memory.is_some() {
            Arc::make_mut(&mut catalog).enable_memory();
        }
        let forum = self.open_board(&mut catalog)?;
        let mut timeline = self.timeline();
        timeline.listen(self.observe_progress);
        let scheduler = super::super::progress::Progress::new(self.progress, self.progress_limits).map_err(|_| {
            ManagedFault::Argument {
                code: "TEAM_PROGRESS_LIMITS",
                message: "invalid progress interval or deadline limits".into(),
            }
        })?;
        Ok(InitialTeam {
            forum,
            memory,
            collaboration,
            members,
            instructions,
            catalog,
            timeline,
            progress_driver: Driver::new(scheduler, self.observe_progress),
        })
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn configure_managed(
        &mut self,
        input: &str,
    ) -> Result<String, ManagedFault> {
        if self.managed.is_some() {
            self.check_seat()?;
        } else if self.detached_lead.is_none() && !self.sessions.is_empty() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let mut config: Config = decode(input)?;
        config.validate()?;
        config.deny_spawn |= config.depth_restricted(false);
        let initial = config.initial()?;
        let template = config.prepare_tool_admission(&initial.catalog);
        let (fresh, configuration, instructions) = Coordinator::configured(config, initial, template);
        let mut lead = JsonSession::from_config(configuration)?;
        let (mut owner, joins) = self.seat(fresh);
        owner.catalog_disclosed |= lead.has_successful_spawn();
        let tool_scope = owner.restrict_catalog(&mut lead, (None, owner.deny_spawn, false));
        // The public catalog filters by name while the model binds callback
        // slots. Publish both views from the same admitted roster.
        let allowed = tool_scope.as_ref().map(|_| {
            lead.tool_catalog
                .iter()
                .filter(|(_, item)| item.control.is_none() && !item.local)
                .map(|(name, _)| name.to_string())
                .collect::<std::collections::BTreeSet<_>>()
        });
        lead.observe_team();
        self.take_seat(lead);
        let setup = owner.worker_factory_effects;
        if joins {
            let view = serde_json::to_value(owner.lead_view(false)).map_err(WireFault::Output)?;
            owner.timeline.member_attached(view);
        }
        let timeline = owner.take_timeline()?;
        self.managed = self.detached_lead.is_none().then_some(owner);
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct LeadSetup {
            setup: bool,
            instructions: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            allowed: Option<std::collections::BTreeSet<String>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            tool_scope: Option<super::roles::Scope>,
            /// The lead joins the team here.
            timeline: Option<Box<serde_json::value::RawValue>>,
        }
        Ok(encode(&LeadSetup {
            setup,
            instructions,
            allowed,
            tool_scope,
            timeline,
        })?)
    }
}

mod initialization;
mod seat;

pub(super) fn worker_access(tools: managed_prompt::Tools) -> managed_catalog::Access {
    match tools {
        managed_prompt::Tools::Disabled => managed_catalog::Access::Disabled,
        managed_prompt::Tools::Reporting => managed_catalog::Access::Reporting,
        managed_prompt::Tools::Full => managed_catalog::Access::Full,
    }
}

pub(super) fn install_controls(config: &mut SessionConfig, catalog: &Catalog, access: managed_catalog::Access) {
    let controls = catalog.registered(access);
    let before = config.tools.len();
    config.tools.extend(controls.map(ToolRegistration::Managed));
    config.use_tool_scheduler |= config.tools.len() != before;
}
