//! Decisions for a newly constructed session. Handles and registration effects stay in the host.
use super::{MemorySelection, SessionOptions};
use crate::{agent_definition::session_options::INVALID_CONVERSATION, io::bridge::policy::Fault, js_json_utf16};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Group {
    Defined,
    Additional,
    Skills,
    Team,
}

/// Which host object supplies the session's task memory.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MemorySource {
    /// Seed from the definition.
    New,
    /// Retain the caller's live resource.
    Instance,
    /// Hydrate saved records.
    Snapshot,
}

impl MemorySource {
    /// Select the memory constructor for a session.
    pub(crate) fn select(instance: bool, snapshot: bool) -> Self {
        if snapshot {
            Self::Snapshot
        } else if instance {
            Self::Instance
        } else {
            Self::New
        }
    }
}

/// Required user input capability, checked before limit and catalog validation.
pub(crate) fn require_broker(mode: &str) -> bool {
    mode == "deep-human-in-loop"
}

/// Failure shared by session admission and the sequential policy port.
pub(crate) fn missing_broker(id: &str) -> Fault {
    Fault::new(
        "TypeError",
        format!("agent '{id}' requires a userInput broker in deep-human-in-loop mode"),
    )
}

/// A non-empty allowlist requires catalog validation even with no sources.
pub(crate) fn needs_skills(sources: u64, allowed: Option<u64>) -> bool {
    let Ok(active) = crate::agent_definition::capabilities::enabled::<_, std::convert::Infallible>(
        allowed,
        || Ok(sources),
        || Ok(allowed.unwrap_or_default()),
    );
    active
}

/// No projection without a base catalog. Do not inspect an optional filter on the empty path.
pub(crate) fn project_team_catalog<E>(catalog: bool, filter: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    if catalog { filter() } else { Ok(false) }
}

/// Resolve the tools visible to a team member.
pub(crate) fn team_access(enabled: bool, access: Option<&str>) -> Option<&'static str> {
    use crate::team::{managed_prompt::Tools, membership};
    match membership::access(!enabled, access == Some("reporting")) {
        Tools::Reporting => Some("reporting"),
        Tools::Full => Some("full"),
        Tools::Disabled => None,
    }
}

/// Instructions for creating a session after entry validation.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Construction {
    mode: Option<&'static str>,
    sections: bool,
    conversation_error: Option<Fault>,
    history: bool,
    images: bool,
    skills: bool,
    groups: Vec<Group>,
    team_tools: Option<&'static str>,
    programs: bool,
    choice: bool,
    memory: MemorySource,
    attach: bool,
    compaction: super::CompactionSource,
}

pub(in crate::run_engine::session) fn valid_id(id: &str) -> bool {
    js_json_utf16::text_size(id).0 <= 256 && crate::agent_mode::definition::valid_text(&js_json_utf16::units(id), false)
}

impl SessionOptions {
    pub(in crate::run_engine) fn validate_broker(&self) -> Result<(), Fault> {
        if require_broker(&self.mode) && !self.broker {
            return Err(missing_broker(&self.id));
        }
        Ok(())
    }

    pub(in crate::run_engine) fn construction(&self, conversation: Option<&Value>) -> Construction {
        let skills = needs_skills(
            u64::from(self.skills) + u64::from(self.extra_skills),
            self.allowed.map(u64::from),
        );
        let team_tools = team_access(self.team && self.team_enabled, self.access.as_deref());
        let memory = MemorySource::select(self.selected_memory() == MemorySelection::Session, self.snapshot);
        Construction {
            mode: match self.mode.as_str() {
                "basic" | "deep" | "deep-human-in-loop" => None,
                _ => Some("basic"),
            },
            sections: self.sections || self.extra_sections,
            conversation_error: conversation
                .filter(|id| !id.as_str().is_some_and(valid_id))
                .map(|_| Fault::new("TypeError", INVALID_CONVERSATION)),
            history: self.history,
            images: self.images,
            skills,
            groups: self.groups(skills, team_tools.is_some()),
            team_tools,
            programs: self.code_mode.unwrap_or(self.default_code_mode) || self.programs,
            choice: self.named_choice,
            memory,
            attach: self.team,
            compaction: self.compaction.source(),
        }
    }

    fn groups(&self, skills: bool, team: bool) -> Vec<Group> {
        [
            self.tools.then_some(Group::Defined),
            self.extra_tools.then_some(Group::Additional),
            skills.then_some(Group::Skills),
            team.then_some(Group::Team),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_engine::agent::Definition;
    use serde_json::json;

    #[test]
    fn builder_and_packet_agree_about_inherited_memory() -> serde_json::Result<()> {
        let definition = Definition {
            id: "a".into(),
            ..Default::default()
        };
        let builder = definition.session_options();
        let packet: SessionOptions = serde_json::from_value(json!({"id":"a","mode":"basic"}))?;
        assert_eq!(
            serde_json::to_value(builder.construction(None))?,
            serde_json::to_value(packet.construction(None))?
        );
        Ok(())
    }

    #[test]
    fn selected_groups_have_registration_order_and_preserve_an_empty_override() -> serde_json::Result<()> {
        let packet: SessionOptions = serde_json::from_value(json!({
            "tools": true, "extraTools": true, "team": true, "teamEnabled": true, "skills": 1, "access": "reporting"
        }))?;
        let plan = serde_json::to_value(packet.construction(None))?;
        assert_eq!(
            plan.get("groups"),
            Some(&json!(["defined", "additional", "skills", "team"]))
        );
        assert_eq!(plan.get("teamTools"), Some(&json!("reporting")));
        let empty: SessionOptions = serde_json::from_value(json!({"extraTools":true, "skills":1, "allowed":0}))?;
        let plan = serde_json::to_value(empty.construction(None))?;
        assert_eq!(plan.get("groups"), Some(&json!(["additional"])));
        Ok(())
    }
}
