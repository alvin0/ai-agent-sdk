use super::super::tool_names::SKILL_TOOL_NAMES;
use crate::run_engine::agent::ToolSchema;
use serde_json::json;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Load,
    Search,
    Read,
}

impl Kind {
    pub(crate) const ORDER: [Self; 3] = [Self::Load, Self::Search, Self::Read];

    pub(crate) fn operation(self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Read => "read",
            Self::Search => "search",
        }
    }

    pub(crate) fn schema(self, timeout: Option<u32>) -> ToolSchema {
        let [load, search, read] = SKILL_TOOL_NAMES;
        let (name, description, parameters) = match self {
            Self::Load => (
                load,
                "Load the complete instructions for one available skill before following it.",
                json!({ "type": "object", "properties": { "skillId": { "type": "string" } },
                    "required": ["skillId"], "additionalProperties": false }),
            ),
            Self::Read => (
                read,
                "Read one text resource or one Markdown section bundled with a loaded skill.",
                json!({ "type": "object", "properties": {
                    "skillId": {"type": "string"}, "path": {"type": "string"},
                    "section": {"type": ["string", "null"],
                        "description": "Exact Markdown heading, or null for the whole file."},
                    "offset": {"type": "integer", "minimum": 0,
                        "description": "Character offset within the file or selected section."},
                    "maxChars": {"type": "integer", "minimum": 1,
                        "description": "Requested chunk size, capped by the agent policy."},
                }, "required": ["skillId", "path"], "additionalProperties": false }),
            ),
            Self::Search => (
                search,
                concat!(
                    "Search resources from one skill already loaded with load_skill; ",
                    "never searches the whole catalog."
                ),
                json!({ "type": "object", "properties": { "query": { "type": "string" },
                    "skillId": { "type": "string", "description": "One skill already activated with load_skill." } },
                    "required": ["query", "skillId"], "additionalProperties": false }),
            ),
        };
        ToolSchema {
            name: name.into(),
            description: description.into(),
            parameters,
            timeout: timeout.map(|ms| Duration::from_millis(u64::from(ms))),
        }
    }

    pub(crate) fn metadata<T, E>(
        self,
        id: T,
        text: impl Fn(&'static str) -> T,
        resource: impl FnOnce(Option<&str>) -> Result<T, E>,
    ) -> Result<Vec<(&'static str, T)>, E> {
        let label = if self == Self::Search { "skill-search" } else { "skill" };
        let mut fields = vec![("kind", text(label)), ("skillId", id)];
        match self {
            Self::Search => (),
            Self::Load => fields.push(("resourcePath", resource(None)?)),
            Self::Read => fields.push(("resourcePath", resource(Some("#"))?)),
        }
        Ok(fields)
    }

    pub(crate) fn requires_active(visible: Option<bool>) -> bool {
        visible == Some(true)
    }

    pub(crate) fn invocation(self, visible: Option<bool>, active: bool) -> Result<(), Denied> {
        match visible {
            None => Err(Denied("unknown skill '", "'")),
            Some(false) => Err(Denied("skill '", "' is not model-invocable")),
            Some(true) if self != Self::Load && !active => {
                Err(Denied("skill '", "' must be loaded with load_skill first"))
            }
            Some(true) => Ok(()),
        }
    }
}

pub(crate) struct Denied(pub(crate) &'static str, pub(crate) &'static str);

impl Denied {
    pub(crate) fn loaded<T>(skill: Option<T>, allowed: impl FnOnce(&T) -> bool) -> Result<T, Self> {
        match skill {
            None => Err(Self("skill '", "' is no longer available")),
            Some(value) if !allowed(&value) => Err(Self("skill '", "' is no longer model-invocable")),
            Some(value) => Ok(value),
        }
    }

    pub(in crate::skill) fn message(&self, id: &str) -> String {
        format!("{}{id}{}", self.0, self.1)
    }
}
