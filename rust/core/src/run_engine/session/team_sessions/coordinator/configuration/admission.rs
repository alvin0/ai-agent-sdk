//! Admit a lead using the same template for wire and native callers.
use super::{Config, Coordinator, Fault, JsonSession, ManagedFault, TeamRun, WireFault, decode, encode};

/// Initial grants and instructions for the lead.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct LeadSetup {
    setup: bool,
    pub(super) instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed: Option<std::collections::BTreeSet<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_scope: Option<super::super::roles::Scope>,
    /// The lead joins the team here.
    timeline: Option<Box<serde_json::value::RawValue>>,
}

impl TeamRun {
    /// Check existing ownership before asking for any new settings.
    pub(in crate::run_engine::session::team_sessions) fn configure_managed(
        &mut self,
        input: &str,
    ) -> Result<String, ManagedFault> {
        self.check_owner()?;
        match self.install(decode(input)?) {
            Ok(setup) => Ok(encode(&setup)?),
            Err(ManagedFault::Roster {
                code: super::guards::UNSHARED,
                message,
            }) => {
                let fault = crate::io::bridge::policy::Fault::new("Error", message);
                super::super::host_send::Refusal::Type(fault).answer()
            }
            Err(error) => Err(error),
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn check_owner(&self) -> Result<(), ManagedFault> {
        if self.managed.is_some() {
            self.check_seat()?;
        } else if self.detached_lead.is_none() && !self.sessions.is_empty() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }

        Ok(())
    }

    /// Install the coordinator and derive restrictions from the admitted roster.
    pub(in crate::run_engine::session::team_sessions) fn install(
        &mut self,
        mut config: Config,
    ) -> Result<LeadSetup, ManagedFault> {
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
            let view = owner.lead_view(false).attachment();
            owner.timeline.member_attached(view);
        }
        let timeline = owner.take_timeline()?;
        self.managed = self.detached_lead.is_none().then_some(owner);

        Ok(LeadSetup {
            setup,
            instructions,
            allowed,
            tool_scope,
            timeline,
        })
    }
}
