//! Install the validated catalog and reservation state before the first operation.
use super::super::{RequestLimits, SettlementQueue, TeamIdentity, TeamLimits, push_batches::PushBatches};
use super::{Config, Coordinator, InitialTeam, SessionConfig, managed_catalog};
impl Coordinator {
    pub(super) fn configured(
        mut config: Config,
        initial: InitialTeam,
        template: SessionConfig,
    ) -> (Self, SessionConfig, String) {
        let owner = Self {
            deny_child_spawn: config.depth_restricted(true),
            disclose_guidance: config.discloses_guidance(),
            identity: config.take_identity(),
            limits: config.limits(),
            model_inputs: config.model_inputs(),
            worker_factory_effects: config.needs_setup(),
            prompt_setup: !config.worker_factory_effects && !config.custom_delivery,
            forum: initial.forum,
            memory: initial.memory,
            lead_name: config.lead_name,
            lead_agent_id: config.lead_agent_id,
            lead_description: config.lead_description,
            lead_only_tools: config.lead_only_tools,
            lead_conversation_id: config.lead_conversation_id,
            lead_run: Default::default(),
            lead_outcome_override: None,
            members: initial.members,
            notices: SettlementQueue::default(),
            caller_mail: config.custom_delivery.then(Default::default),
            lead_received: super::super::received::Received::default(),
            lead_driven: Default::default(),
            leaving: Default::default(),
            wakes: Default::default(),
            worker_received: std::collections::BTreeMap::new(),
            mailbox: config.delivery.mailbox(),
            hosted: super::super::hosted_peers::HostedPeers::default(),
            host_waits: super::super::host_waits::HostWaits::default(),
            confirmations: Default::default(),
            linked_sends: super::super::linked_delivery::Sends::default(),
            delivery: config.delivery,
            worker_tools: config.worker_tools,
            worker_timeout_ms: config.worker_timeout_ms,
            spawn_timeout_ms: config.spawn_timeout_ms,
            live_settlement: config.live_settlement,
            wake_on_settlement: !config.manual_lead,
            template: Box::new(template),
            default_spawn_context: config.default_spawn_context,
            roles: config.roles,
            deny_spawn: config.deny_spawn,
            worker_uses_lead_tools: config.worker_uses_lead_tools,
            next_address: 0,
            catalog: initial.catalog,
            caller_tools: Default::default(),
            collaboration: initial.collaboration,
            catalog_disclosed: false,
            model_tool_surface: config.model_tool_surface,
            protected_workers: config.protected_workers,
            push_batches: PushBatches::default(),
            progress: config.progress,
            progress_driver: initial.progress_driver,
            timeline: initial.timeline,
            closing: false,
            lead_wake_pending: false,
            redirects: super::super::redirects::Redirects::default(),
            automatic_lead: !config.manual_lead,
            lead_join: super::super::lead_join::Invocations::default(),
        };
        (owner, config.lead, initial.instructions)
    }
}
impl Config {
    fn take_identity(&mut self) -> TeamIdentity {
        let guidance = crate::team::managed_prompt::lead_guidance(
            self.delegation_mode,
            self.manual_lead,
            (self.model_tool_surface, self.deny_spawn, self.eager_catalog),
        );
        TeamIdentity::new(
            std::mem::take(&mut self.identity_seed),
            std::mem::take(&mut self.team_id),
            guidance,
        )
    }
    fn model_inputs<T>(&self) -> super::super::input_queue::InputQueue<T> {
        super::super::input_queue::InputQueue::new(usize::try_from(self.max_pending_inputs).unwrap_or(usize::MAX))
    }

    fn limits(&self) -> TeamLimits {
        TeamLimits {
            request: RequestLimits {
                task: self.max_task_bytes,
                specialty: self.max_specialty_bytes,
            },
            message_bytes: self.message_byte_limit,
            dependency_report_bytes: usize::try_from(self.max_dependency_report_bytes).unwrap_or(usize::MAX),
            retained_workers: usize::try_from(self.max_retained_workers.unwrap_or(256)).unwrap_or(usize::MAX),
        }
    }

    fn discloses_guidance(&self) -> bool {
        self.collaboration.is_none()
            && !self.eager_catalog
            && !self.deny_spawn
            && matches!(self.model_tool_surface, managed_catalog::Surface::Lean)
    }
}
