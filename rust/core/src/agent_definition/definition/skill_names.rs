//! Agent-level namespaces for inline definitions, providers and reserved controls.
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Claims {
    allowed: HashSet<String>,
    sources: HashSet<(bool, String)>,
}

impl Claims {
    pub(crate) fn allowed(&mut self, id: &str) -> Result<(), String> {
        if !self.allowed.insert(id.to_owned()) {
            return Err(format!("agent has duplicate allowed skill '{id}'"));
        }
        Ok(())
    }
    pub(crate) fn source(&mut self, direct: bool, id: &str) -> Result<(), String> {
        if !self.sources.insert((direct, id.to_owned())) {
            let label = if direct { "inline skill" } else { "skill provider" };
            return Err(format!("agent has duplicate {label} '{id}'"));
        }
        Ok(())
    }
}

pub(crate) fn reserved(mut contains: impl FnMut(&str) -> bool) -> Result<(), String> {
    for reserved in crate::skill::tool_names::SKILL_TOOL_NAMES {
        if contains(reserved) {
            return Err(format!("agent tool '{reserved}' collides with the skill runtime"));
        }
    }
    Ok(())
}
