//! Install the validated catalog and reservation state before the first operation.
use super::super::{RequestLimits, SettlementQueue, TeamIdentity, push_batches::PushBatches};
use super::{Config, Coordinator, InitialTeam, SessionConfig, managed_catalog};
impl Coordinator {
    pub(super) fn configured(
        config: Config,
        initial: InitialTeam,
        template: SessionConfig,
    ) -> (Self, SessionConfig, String) {
        let deny_child_spawn = config.depth_restricted(true);
        let disclose_guidance = config.discloses_guidance();
        let owner = Self {
            request_limits: config.request_limits(),
            model_inputs: config.model_inputs(),
            forum: initial.forum,
            memory: initial.memory,
            lead_name: config.lead_name,
            lead_agent_id: config.lead_agent_id,
            lead_description: config.lead_description,
            lead_only_tools: config.lead_only_tools,
            lead_conversation_id: config.lead_conversation_id,
            last_lead_outcome: None,
            lead_outcome_override: None,
            members: initial.members,
            notices: SettlementQueue::default(),
            caller_mail: config.custom_delivery.then(Default::default),
            lead_received: super::super::received::Received::default(),
            lead_driven: Default::default(),
            woken: Default::default(),
            worker_received: std::collections::BTreeMap::new(),
            identity: TeamIdentity::new(config.identity_seed, config.team_id),
            message_byte_limit: config.message_byte_limit,
            dependency_report_bytes: usize::try_from(config.max_dependency_report_bytes).unwrap_or(usize::MAX),
            mailbox: config.delivery.mailbox(),
            hosted: super::super::hosted_peers::HostedPeers::default(),
            host_waits: super::super::host_waits::HostWaits::default(),
            linked_sends: super::super::linked_delivery::Sends::default(),
            delivery: config.delivery,
            worker_tools: config.worker_tools,
            worker_timeout_ms: config.worker_timeout_ms,
            spawn_timeout_ms: config.spawn_timeout_ms,
            worker_factory_effects: config.worker_factory_effects,
            live_settlement: config.live_settlement,
            wake_on_settlement: !config.manual_lead || (!config.live_settlement && config.collaboration.is_some()),
            template: Box::new(template),
            default_spawn_context: config.default_spawn_context,
            roles: config.roles,
            deny_spawn: config.deny_spawn,
            deny_child_spawn,
            worker_uses_lead_tools: config.worker_uses_lead_tools,
            next_address: 0,
            max_retained_workers: usize::try_from(config.max_retained_workers.unwrap_or(256)).unwrap_or(usize::MAX),
            catalog: initial.catalog,
            collaboration: initial.collaboration,
            catalog_disclosed: false,
            model_tool_surface: config.model_tool_surface,
            protected_workers: config.protected_workers,
            push_batches: PushBatches::default(),
            disclose_guidance,
            progress: config.progress,
            progress_driver: initial.progress_driver,
            timeline: initial.timeline,
            closing: false,
            lead_wake_pending: false,
            redirects: super::super::redirects::Redirects::default(),
            automatic_lead: !config.manual_lead || config.collaboration.is_some(),
            lead_join: super::super::lead_join::Invocations::default(),
        };
        (owner, config.lead, initial.instructions)
    }
}
impl Config {
    fn model_inputs<T>(&self) -> super::super::input_queue::InputQueue<T> {
        super::super::input_queue::InputQueue::new(usize::try_from(self.max_pending_inputs).unwrap_or(usize::MAX))
    }

    fn request_limits(&self) -> RequestLimits {
        RequestLimits {
            task: self.max_task_bytes,
            specialty: self.max_specialty_bytes,
        }
    }

    fn discloses_guidance(&self) -> bool {
        self.collaboration.is_none()
            && !self.eager_catalog
            && !self.deny_spawn
            && matches!(self.model_tool_surface, managed_catalog::Surface::Lean)
    }
}
