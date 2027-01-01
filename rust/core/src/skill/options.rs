//! User policy for the three skill tools.
use super::{
    catalog, catalog_operations, render,
    sdk::{SkillError, SkillSummary},
};
use serde::{Deserialize, Serialize};

/// Limits shared by discovery, the instruction prompt and each skill tool.
/// Start with [Default] and change the fields appropriate to the application.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentSkillOptions {
    /// Prompt catalog length in UTF-16 units. Defaults to 8000.
    pub max_catalog_chars: u32,
    /// Search hits per call. Defaults to 12.
    pub search_limit: u32,
    /// Maximum text per read. Defaults to 10000 UTF-16 units.
    pub max_whole_resource_chars: u32,
    /// Maximum manifest length in a load result. Defaults to 4000 UTF-16 units.
    pub max_manifest_chars: u32,
    /// Maximum search response length. Defaults to 8000 UTF-16 units.
    pub max_search_result_chars: u32,
    /// Files inspected per search. Defaults to 32.
    pub max_search_resources: u32,
    /// Search input budget. Defaults to 200000 UTF-16 units.
    pub max_search_input_chars: u32,
    /// Body timeout in milliseconds. No additional deadline by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_timeout_ms: Option<u32>,
    /// Number of admitted definitions. Defaults to 1024.
    pub max_skills: u32,
    /// Serialized discovery budget. Defaults to 4 MiB.
    pub max_discovery_bytes: u32,
}

pub(super) const DEFAULTS: AgentSkillOptions = AgentSkillOptions {
    max_catalog_chars: 8000,
    search_limit: 12,
    max_whole_resource_chars: 10000,
    max_manifest_chars: 4000,
    max_search_result_chars: 8000,
    max_search_resources: 32,
    max_search_input_chars: 200000,
    operation_timeout_ms: None,
    max_skills: catalog_operations::MAX_ENTRIES,
    max_discovery_bytes: catalog_operations::MAX_BYTES,
};

impl Default for AgentSkillOptions {
    fn default() -> Self {
        DEFAULTS
    }
}

impl AgentSkillOptions {
    /// Reject out-of-range limits before the catalog or tool is used.
    pub fn validate(&self) -> Result<(), SkillError> {
        let values = [
            Some(self.max_catalog_chars),
            Some(self.search_limit),
            Some(self.max_whole_resource_chars),
            Some(self.max_manifest_chars),
            Some(self.max_search_result_chars),
            Some(self.max_search_resources),
            Some(self.max_search_input_chars),
            self.operation_timeout_ms,
            Some(self.max_skills),
            Some(self.max_discovery_bytes),
        ];
        for (value, (key, _, min, max)) in values.into_iter().zip(super::tool_options::OPTIONS) {
            if let Some(value) = value {
                super::tool_options::check(key, Some(u64::from(value)), min, max).map_err(SkillError::fault)?;
            }
        }
        Ok(())
    }

    /// Append the bounded catalog to instructions. Hidden skills never consume the prompt budget.
    pub fn render_catalog(&self, instructions: &str, summaries: &[SkillSummary]) -> Result<String, SkillError> {
        self.validate()?;
        let visible = summaries
            .iter()
            .filter_map(|row| catalog::listed(row, row.invocation.model_invocable));
        let rows = visible.map(|row| {
            Ok(catalog::entry(
                render::wide(&row.id),
                render::wide(&row.name),
                render::wide(&row.description),
                row.when_to_use.as_deref().map(render::wide),
            ))
        });
        let limit = usize::try_from(self.max_catalog_chars).unwrap_or(usize::MAX);
        let mut prompt = instructions.to_owned();
        if let Some(text) = catalog::bounded(rows, limit).map_err(SkillError::fault)? {
            prompt.push_str(catalog::SEPARATOR);
            prompt.push_str(&String::from_utf16_lossy(&text));
        }
        Ok(prompt)
    }
}
