//! Native definitions supply actual session configurations at admission.
//! The coordinator applies roles, limits and worker tool permissions.
use super::super::super::resident::{DEFAULT_SPAWN_SETUP_TIMEOUT_MS, ModelToolSurface, Settings, TeamOptions};
use super::{
    Config, SessionConfig, TeamRun, default_dependency_limit, default_message_limit, default_pending_inputs,
    default_specialty_limit, default_task_limit, default_workers,
};
use crate::run_engine::session::agent::{Definition, Error, Moment};
use crate::team::factory::{Access, Source, access};

impl super::super::Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn eager(&self) -> bool {
        self.catalog.eager()
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn open_resident(
        &mut self,
        (lead, worker): (&Definition, &Definition),
        settings: Settings,
        now: Moment,
    ) -> Result<String, Error> {
        self.check_owner()?;
        if settings
            .lead_conversation_id
            .as_deref()
            .is_some_and(|id| !crate::run_engine::agent::options::creation::valid_id(id))
        {
            return Err(Error::config(
                crate::agent_definition::session_options::INVALID_CONVERSATION,
            ));
        }
        let lead_config = lead.configuration(now.at.clone())?;
        let mut worker_config = worker.configuration(now.at.clone())?;
        worker_config.worker_finalization(worker.limits.finalize_steps);
        let config = Config::resident((lead_config, worker_config), lead.id.clone(), settings, now)?;
        let instructions = self.install(config)?.instructions;
        if let Some(shared) = self.managed.as_mut().and_then(|o| o.collaboration.as_mut()) {
            shared.resident = true;
        }
        Ok(instructions)
    }
}
impl Config {
    fn resident(
        (lead, worker): (SessionConfig, SessionConfig),
        lead_agent_id: String,
        settings: Settings,
        now: Moment,
    ) -> Result<Self, Error> {
        let limits = settings.limits;
        let (worker, inherited) = worker_template(worker, &settings);
        let mut options = settings.options;
        let (policy, catalog) = (options.coordination(), options.catalog());
        Ok(Self {
            delivery: options.delivery(),
            message_board: crate::team::forum::Config::resident(options.message_board, settings.board_store),
            memory: crate::team::memory::Config::resident(options.memory, settings.memory_store),
            identity_seed: settings.seed,
            lead_conversation_id: settings.lead_conversation_id.or_else(|| Some(settings.id.clone())),
            team_id: settings.id,
            lead_name: settings.lead,
            lead_agent_id,
            custom_delivery: false,
            collaboration: collaboration(options.collaboration, limits.worker_timeout_ms)?,
            lead_description: options.lead_description,
            lead_only_tools: options.lead_only_tools,
            opened_at: Some(now.into()),
            max_task_bytes: options.max_task_bytes.map_or_else(default_task_limit, u64::from),
            max_workers: limits.workers.unwrap_or_else(default_workers),
            max_queued: limits.queued,
            max_retained_workers: limits.retained.map(u64::from),
            max_dependency_report_bytes: limit(options.max_dependency_report_bytes, default_dependency_limit),
            worker_timeout_ms: limits.worker_timeout_ms,
            spawn_timeout_ms: options.spawn_timeout_ms.or(Some(DEFAULT_SPAWN_SETUP_TIMEOUT_MS)),
            worker_factory_effects: settings.factories.enabled(),
            live_settlement: false,
            message_byte_limit: options.mailbox.max_message_bytes.unwrap_or_else(default_message_limit),
            require_worker_text: options.require_worker_text,
            lead,
            worker_template: Some(Box::new(worker)),
            worker_uses_lead_tools: inherited,
            missing_worker_guards: Default::default(),
            delegation_mode: options.delegation_mode,
            manual_lead: policy.manual,
            worker_tools: options.worker_team_tools,
            default_spawn_context: Some(options.default_spawn_context),
            roles: role_definitions(options.roles)?,
            max_specialty_bytes: limit(options.max_specialty_bytes, default_specialty_limit),
            max_pending_inputs: limit(options.max_pending_inputs, default_pending_inputs),
            deny_spawn: false,
            depth: options.depth.map(u64::from),
            max_depth: limits.max_depth.map(u64::from),
            write_scope_policy: options.write_scope_policy,
            eager_catalog: catalog.eager,
            model_tool_surface: catalog.instructions,
            protected_workers: policy.protected,
            progress: options.progress_updates,
            progress_limits: options.progress_limits,
            observe_progress: false,
        })
    }
}

fn role_definitions(
    roles: Vec<super::super::super::resident::WorkerRole>,
) -> Result<super::super::super::roles::Roles, Error> {
    super::super::super::roles::Roles::try_from(roles).map_err(|error| Error::config(error.to_string()))
}

fn worker_template(mut worker: SessionConfig, settings: &Settings) -> (SessionConfig, bool) {
    let source = Source::select(settings.factories.definition, !settings.generated);
    let grant = access(source != Source::Lead, false, settings.options.inherit_lead_tools);
    if grant == Access::Strip {
        worker.tools.clear();
        worker.managed_skill_tools.clear();
    }
    (worker, grant == Access::Inherit)
}

fn collaboration(
    settings: Option<super::super::super::resident::CollaborationOptions>,
    timeout: Option<u32>,
) -> Result<Option<serde_json::Value>, Error> {
    settings.map(|options| options.settings(timeout)).transpose()
}

impl TeamOptions {
    fn delivery(&mut self) -> super::DeliveryLimits {
        super::DeliveryLimits {
            depth: self.team_depth.map(u64::from).unwrap_or_default(),
            parent_team_id: self.parent_team_id.take(),
            ..super::DeliveryLimits::resident(self.mailbox, self.max_members)
        }
    }

    fn coordination(&self) -> crate::team::factory::Coordination {
        crate::team::factory::coordination(self.auto_lead_coordination, self.allow_model_worker_cancellation)
    }
    fn catalog(&self) -> crate::team::managed_catalog::Disclosure {
        crate::team::managed_catalog::disclosure(
            matches!(self.model_tool_surface, ModelToolSurface::Legacy),
            self.progressive_tool_disclosure == Some(false),
        )
    }
}

fn limit(requested: Option<u32>, default: fn() -> u64) -> u64 {
    requested.map_or_else(default, u64::from)
}
