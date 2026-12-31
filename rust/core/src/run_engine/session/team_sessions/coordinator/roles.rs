use super::super::roles::Role;
use super::{Coordinator, JsonSession, ManagedFault, MemberId, Registration, SessionConfig, managed_prompt, worker_id};
use crate::run_engine::protocol::ToolRegistration;
use crate::run_engine::session::managed_request::Context;
use std::sync::Arc;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Scope {
    slots: Vec<u32>,
    pub(super) restrict_domain: bool,
}

/// The selected source belongs to the reservation, never to the host reply.
/// A replaced session profile can still require a live schema projection.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Launch {
    slot: MemberId,
    source: super::super::worker_setup::Source,
    callable_only: bool,
}
impl Launch {
    pub(super) fn new(slot: MemberId, source: super::super::worker_setup::Source, drive: &serde_json::Value) -> Self {
        Self {
            slot,
            source,
            callable_only: crate::run_engine::session::host_access::config::plain_worker_layout(drive["mode"].as_str()),
        }
    }
}

/// Select the driver from the admitted role and the host capabilities reported at setup.
pub(super) fn worker_driver(drive: &serde_json::Value, scope: Option<&Scope>) -> serde_json::Value {
    let domain = !scope.is_some_and(|s| s.restrict_domain);
    let native = domain && drive["native"].as_u64().unwrap_or_default() > 0;
    let fallback =
        crate::team::worker_launch::Delivery::fallback(drive["lifecycle"] == true, drive["sessionObserver"] == true);
    let visitor = drive["visitor"] == true || fallback;
    let mut driver = serde_json::json!({
        "requestBytes": drive.get("requestBytes"), "fallback":fallback,
        "first": drive.get("first"),
        "discover": drive["skills"].as_u64().unwrap_or_default()>0
            || drive["extra"].as_u64().unwrap_or_default()>0,
        "scope": if scope.is_some() {"setup"} else {"transport"},
        "domain":domain, "native":native,
        "interactive":drive["mode"]=="deep-human-in-loop",
        "publish":drive["timeout"]==true || visitor,
        "observe":drive["noop"]!=true,
        "instructions":drive["instructions"]!=0,
        "delivery": if visitor {"observed"}else{"direct"},
    });
    if let Some(fields) = driver.as_object_mut() {
        if drive["format"] == "json_schema" {
            fields.insert("structured".into(), true.into());
        }
        if native {
            fields.insert("nativeTools".into(), true.into());
        }
    }
    driver
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn refused_spawn_context(
        &self,
        role: Option<&str>,
        context: Option<&str>,
    ) -> Context {
        let resolved = match self.resolve_role(role) {
            Ok(role) => role,
            Err(_) => return Context::Fresh,
        };
        resolved
            .and_then(|role| role.context())
            .or(match context {
                Some("fork") => Some(Context::Fork),
                Some("fresh") => Some(Context::Fresh),
                _ => None,
            })
            .or(self.default_spawn_context)
            .unwrap_or_default()
    }

    pub(super) fn resolve_role(&self, name: Option<&str>) -> Result<Option<Role<'_>>, ManagedFault> {
        self.roles
            .resolve(name)
            .map(|id| id.and_then(|id| self.roles.get(id)))
            .map_err(|error| ManagedFault::Roster {
                code: "TEAM_INVALID_ROLE",
                message: error.to_string(),
            })
    }

    pub(in crate::run_engine::session::team_sessions) fn member_role(&self, member: MemberId) -> Option<Role<'_>> {
        let id = worker_id(member).ok()?;
        self.resolve_role(self.members.worker_role(id)).ok().flatten()
    }

    pub(in crate::run_engine::session::team_sessions) fn member_tool_access(
        &self,
        member: MemberId,
    ) -> managed_prompt::Tools {
        self.member_role(member)
            .map_or(self.worker_tools, |role| role.access(self.worker_tools))
    }

    pub(super) fn install_scoped_worker_controls(
        &self,
        config: &mut SessionConfig,
        (role, dependencies): (Option<&Role<'_>>, bool),
    ) {
        use super::configuration::{install_controls, worker_access};
        let access = role.map_or(self.worker_tools, |role| role.access(self.worker_tools));
        config
            .tools
            .retain(|tool| !matches!(tool, ToolRegistration::Managed(_)));
        if dependencies {
            config.tools.push(ToolRegistration::Managed(
                crate::team::managed_catalog::Tool::DependencyResult,
            ));
            config.use_tool_scheduler = true;
        }
        install_controls(config, &self.catalog, worker_access(access));
        if self.memory.is_some() && role.is_some_and(|r| !r.memory()) {
            config
                .tools
                .retain(|t| !matches!(t,ToolRegistration::Managed(kind) if kind.is_memory()));
        }
    }

    pub(super) fn restrict_catalog(
        &self,
        session: &mut JsonSession,
        (role, deny_spawn, inherited): (Option<&Role<'_>>, bool, bool),
    ) -> Option<Scope> {
        let role = role.filter(|role| role.restricted());
        let excludes_inherited = |name: &str, awaits_person: bool| {
            inherited
                && (awaits_person || self.lead_only_tools.contains(name) || !crate::team::inheritable_tool_name(name))
        };
        if role.is_none()
            && (!inherited
                || !session.tool_catalog.iter().any(|(name, item)| {
                    item.control.is_none() && !item.local && excludes_inherited(name, item.awaits_person)
                }))
            && (!deny_spawn
                || !["spawn_agent", "spawn_agents"]
                    .iter()
                    .any(|name| session.tool_catalog.contains_key(*name)))
        {
            return None;
        }
        let catalog = Arc::make_mut(&mut session.tool_catalog);
        let skill_tools = &session.config.managed_skill_tools;
        catalog.retain(|name, item| {
            item.local
                || item.control.is_some()
                || (!excludes_inherited(name, item.awaits_person)
                    && !(deny_spawn && spawn_control(name))
                    && role.is_none_or(|role| role.allows_tool(name) && !skill_tools.contains(name)))
        });
        let mut slots = catalog
            .values()
            .filter(|item| !item.local && item.control.is_none())
            .map(|item| item.id.0)
            .collect::<Vec<_>>();
        slots.sort_unstable();
        Some(Scope {
            slots,
            restrict_domain: role.is_some(),
        })
    }

    pub(super) fn worker_instructions(&self, registration: &Registration) -> Result<String, ManagedFault> {
        let role = self.resolve_role(registration.role())?;
        let tools = role
            .as_ref()
            .map_or(self.worker_tools, |role| role.access(self.worker_tools));
        let mode = (self.model_tool_surface, role.as_ref().map(Role::instructions));
        let name = registration.name();
        if self.collaboration.is_some() {
            let guidance = managed_prompt::collaborative_worker(name, registration.writes(), mode.1);
            return Ok(super::collaboration::instructions(
                &self.identity.team_id,
                name,
                &guidance,
            ));
        }
        if matches!(self.model_tool_surface, crate::team::managed_catalog::Surface::Legacy) {
            let mut instructions = self.identity.member_instructions(
                name,
                matches!(tools, managed_prompt::Tools::Full),
                matches!(tools, managed_prompt::Tools::Disabled),
            );
            instructions.push(' ');
            instructions.push_str(&managed_prompt::worker_guidance(
                name,
                registration.writes(),
                tools,
                mode,
            ));
            return Ok(instructions);
        }
        Ok(managed_prompt::assigned_worker(
            name,
            registration.writes(),
            tools,
            mode,
        ))
    }
}

fn spawn_control(name: &str) -> bool {
    matches!(name, "spawn_agent" | "spawn_agents")
}

pub(super) fn model_guidance(progress: bool) -> &'static str {
    use crate::team::guidance_text::{DISCLOSED_TEAM_GUIDANCE, PROGRESS_GUIDANCE};
    if progress {
        DISCLOSED_TEAM_GUIDANCE
    } else {
        DISCLOSED_TEAM_GUIDANCE
            .strip_suffix(PROGRESS_GUIDANCE)
            .map_or(DISCLOSED_TEAM_GUIDANCE, str::trim_end)
    }
}
