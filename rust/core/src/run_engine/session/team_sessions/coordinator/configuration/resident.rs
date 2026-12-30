//! Native definitions supply actual session configurations at admission.
//! The coordinator applies roles, limits and worker tool permissions.
use super::super::super::resident::Settings;
use super::{
    Config, SessionConfig, TeamRun, default_dependency_limit, default_message_limit, default_pending_inputs,
    default_specialty_limit, default_task_limit, default_workers, fresh_context,
};
use crate::run_engine::session::agent::{Definition, Error, Moment};

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn open_resident(
        &mut self,
        (lead, worker): (&Definition, &Definition),
        settings: Settings,
        now: Moment,
    ) -> Result<String, Error> {
        self.check_owner()?;
        let lead_config = lead.configuration(now.at.clone())?;
        let worker_config = worker.configuration(now.at.clone())?;
        let config = Config::resident((lead_config, worker_config), lead.id.clone(), settings, now);
        Ok(self.install(config)?.instructions)
    }
}
impl Config {
    fn resident(
        (lead, worker): (SessionConfig, SessionConfig),
        lead_agent_id: String,
        settings: Settings,
        now: Moment,
    ) -> Self {
        let limits = settings.limits;
        Self {
            message_board: None,
            memory: None,
            identity_seed: settings.seed,
            lead_conversation_id: Some(settings.id.clone()),
            team_id: settings.id,
            lead_name: settings.lead,
            lead_agent_id,
            custom_delivery: false,
            collaboration: None,
            lead_description: None,
            lead_only_tools: Default::default(),
            opened_at: Some(now.into()),
            max_task_bytes: default_task_limit(),
            max_workers: limits.workers.unwrap_or_else(default_workers),
            max_queued: limits.queued,
            max_retained_workers: limits.retained.map(u64::from),
            max_dependency_report_bytes: default_dependency_limit(),
            worker_timeout_ms: limits.worker_timeout_ms,
            spawn_timeout_ms: None,
            worker_factory_effects: false,
            live_settlement: false,
            delivery: Default::default(),
            message_byte_limit: default_message_limit(),
            require_worker_text: false,
            lead,
            worker_template: Some(Box::new(worker)),
            worker_uses_lead_tools: false,
            missing_worker_guards: Default::default(),
            delegation_mode: Default::default(),
            manual_lead: false,
            worker_tools: Default::default(),
            default_spawn_context: fresh_context(),
            roles: Default::default(),
            max_specialty_bytes: default_specialty_limit(),
            max_pending_inputs: default_pending_inputs(),
            deny_spawn: false,
            depth: None,
            max_depth: limits.max_depth.map(u64::from),
            write_scope_policy: Default::default(),
            eager_catalog: false,
            model_tool_surface: Default::default(),
            protected_workers: false,
            progress: false,
            progress_limits: Default::default(),
            observe_progress: false,
        }
    }
}
