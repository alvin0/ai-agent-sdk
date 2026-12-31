//! Shared model-facing projection for a team-owned session.
use super::{
    managed_catalog::Surface,
    managed_spawn::{WorkerAccess, render_worker_instructions},
    prompt,
};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
/// Guidance about when the lead should delegate.
pub enum Delegation {
    /// Ask the lead to delegate only on explicit request.
    Explicit,
    /// Encourage delegation when appropriate. This is the default.
    #[default]
    Proactive,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
/// Team controls a worker may use, subject to role and depth restrictions.
pub enum Tools {
    /// Do not expose team controls to workers.
    Disabled,
    /// Let a worker send updates. This is the default.
    #[default]
    Reporting,
    /// Offer all applicable team controls, including delegation where allowed.
    Full,
}

pub(crate) fn collaborative_lead(delegation: Delegation, manual: bool, surface: Surface) -> String {
    let legacy = legacy_lead(delegation, manual).replacen(
        "Keep coordination in the parent.",
        "Coordinate shared work through the task board and bounded peer messages.",
        1,
    );
    match surface {
        Surface::Legacy => legacy,
        Surface::Lean => eager_guidance(&legacy),
    }
}

pub(crate) fn lead(
    (team, name): (&str, &str),
    delegation: Delegation,
    manual: bool,
    (surface, deny_spawn, eager): (Surface, bool, bool),
) -> String {
    let guidance = lead_guidance(delegation, manual, (surface, deny_spawn, eager));
    match surface {
        Surface::Lean => prompt::attachment(name, true, &guidance),
        Surface::Legacy => {
            let identity = super::member_support::instructions(team, name, true, false);
            format!("{identity} {guidance}")
        }
    }
}

pub(crate) fn lead_guidance(
    delegation: Delegation,
    manual: bool,
    (surface, deny_spawn, eager): (Surface, bool, bool),
) -> String {
    let explicit = matches!(delegation, Delegation::Explicit);
    match (surface, deny_spawn, eager) {
        (Surface::Lean, true, _) => eager_guidance(&depth_limited_lead(manual)),
        (Surface::Lean, false, false) => prompt::progressive_lead(explicit, manual),
        (_, true, _) => depth_limited_lead(manual),
        (Surface::Lean, false, true) => eager_guidance(&legacy_lead(delegation, manual)),
        (Surface::Legacy, false, _) => legacy_lead(delegation, manual),
    }
}

pub(super) fn eager_guidance(legacy: &str) -> String {
    format!("{legacy} Use send_input for follow-up work. Close retained agents only when no longer needed.")
}

pub(crate) fn worker(name: &str, writes: &[String], tools: Tools, surface: Surface) -> String {
    assigned_worker(name, writes, tools, (surface, None))
}

pub(crate) fn assigned_worker(
    name: &str,
    writes: &[String],
    tools: Tools,
    (surface, role): (Surface, Option<(&str, &str)>),
) -> String {
    prompt::attachment(name, false, &worker_guidance(name, writes, tools, (surface, role)))
}

pub(crate) fn collaborative_worker(name: &str, writes: &[String], role: Option<(&str, &str)>) -> String {
    let identity = prompt::worker_identity(name, role);
    render_worker_instructions(
        &identity,
        writes.iter().map(String::as_str),
        true,
        WorkerAccess::Collaborative,
    )
}

pub(crate) fn worker_guidance(
    name: &str,
    writes: &[String],
    tools: Tools,
    (surface, role): (Surface, Option<(&str, &str)>),
) -> String {
    let identity = prompt::worker_identity(name, role);
    let access = match tools {
        Tools::Disabled => WorkerAccess::Disabled,
        _ if matches!(surface, Surface::Legacy) => WorkerAccess::Legacy,
        Tools::Reporting => WorkerAccess::Reporting,
        Tools::Full => WorkerAccess::Full,
    };
    render_worker_instructions(&identity, writes.iter().map(String::as_str), false, access)
}

const MANAGED_RUNTIME: &str = concat!(
    "Runtime: results are pushed automatically; wait_agents joins selected workers and returns only new results. ",
    "Finished workers auto-release slots; get_agent_result reads capped retained pages.",
);

fn lead_end(manual: bool) -> &'static str {
    if manual {
        "Use wait_agents when blocked on a worker result; the host controls later turns."
    } else {
        concat!(
            "When only waiting remains, end your turn instead of polling; ",
            "managed coordination collects worker reports ",
            "and continues synthesis. Do not present a final answer before needed reports arrive."
        )
    }
}

fn depth_limited_lead(manual: bool) -> String {
    let strategy = concat!(
        "Delegation depth limit reached. Do the work directly; do not spawn agents. ",
        "Stay responsive to user updates. Review worker reports, resolve gaps, and synthesize the ",
        "caller-requested result in the requested format. Wait sparingly when a result blocks your next step; ",
        "do not busy-poll status or repeat short waits.",
    );
    format!("{strategy} {MANAGED_RUNTIME} {}", lead_end(manual))
}

impl Delegation {
    /// Parse a supplied mode. Absence selects the proactive default.
    pub fn from_name(label: &str) -> Result<Self, &'static str> {
        Self::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(label))
            .map_err(|_| "invalid managed delegationMode")
    }

    pub(crate) fn strategy(self, guidance: &str) -> String {
        let prefix = match self {
            Self::Explicit => concat!(
                "Delegate only when the user or host instructions explicitly ask ",
                "for agents, delegation, or parallel work."
            ),
            Self::Proactive => {
                "Default to doing the work directly; use the team when its benefit outweighs coordination cost."
            }
        };
        format!("{prefix} {guidance}")
    }
}

fn legacy_lead(delegation: Delegation, manual: bool) -> String {
    let strategy = delegation.strategy(super::guidance_text::DELEGATION_STRATEGY);
    let workers = concat!(
        "Use spawn_agent for one worthwhile task; spawn_agents for justified fan-out. ",
        "Overflow queues FIFO within host limits; capacity is a limit, not a target.",
    );
    format!("{strategy} {MANAGED_RUNTIME} {workers} {}", lead_end(manual))
}
