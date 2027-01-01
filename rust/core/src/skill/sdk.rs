//! Skill definitions and ordered catalog admission independent of the application host.
use super::{definition, definition_constants::*, validation};
use crate::skills::{CatalogDecision, SkillCatalogAdmission};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

/// A skill validation, discovery, resource or admission failure.
#[derive(Debug)]
pub struct SkillError(pub String);
impl fmt::Display for SkillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for SkillError {}

impl SkillError {
    pub(crate) fn fault(error: Value) -> Self {
        Self(
            error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Skill provider failed")
                .into(),
        )
    }
}
impl From<serde_json::Error> for SkillError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

/// Availability of a skill to automatic and explicit selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invocation {
    /// Advertise this skill to a model. True by default.
    pub model_invocable: bool,
    /// Permit explicit user selection. True by default.
    pub user_invocable: bool,
}

impl Default for Invocation {
    fn default() -> Self {
        let [(_, model_invocable), (_, user_invocable)] = super::DEFAULT_INVOCATION;
        Self {
            model_invocable,
            user_invocable,
        }
    }
}

/// Discovery metadata. The resource bodies are not part of a summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SkillSummary {
    /// Kebab-case identity, unique within a catalog.
    pub id: String,
    /// Display name, defaults to the id.
    pub name: String,
    /// Short description.
    pub description: String,
    /// Selection hint. Absent by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    /// Invocation permissions.
    pub invocation: Invocation,
    /// Source label.
    pub source: String,
    /// Owning provider.
    pub provider: String,
}

/// Metadata for an inline or external resource.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ResourceSummary {
    /// Relative path under the skill.
    pub path: String,
    /// UTF-16 units for inline resources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_chars: Option<u64>,
    /// Byte length when known for a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// An inline or loaded skill. Construct inline skills with new.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Skill {
    /// Discovery metadata for this definition.
    pub summary: SkillSummary,
    /// Complete instructions, loaded on activation for external skills.
    pub instructions: String,
    /// Available resource paths, empty by default.
    pub resource_manifest: Vec<ResourceSummary>,
    resources: BTreeMap<String, String>,
}

impl Skill {
    /// Define an inline skill. Both invocation modes are enabled by default.
    /// Text and identity are validated together on catalog admission.
    pub fn new(id: &str, description: &str, instructions: &str) -> Self {
        let [(_, source), (_, provider)] = super::DEFAULT_ORIGINS;
        Self {
            summary: SkillSummary {
                id: id.into(),
                name: id.into(),
                description: description.into(),
                when_to_use: None,
                invocation: Invocation::default(),
                source: source.into(),
                provider: provider.into(),
            },
            instructions: instructions.into(),
            resource_manifest: Vec::new(),
            resources: BTreeMap::new(),
        }
    }

    /// Override the display name.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.summary.name = name.into();
        self
    }

    /// Include inline text under a normalized relative resource path.
    pub fn resource(mut self, path: &str, body: &str) -> Result<Self, SkillError> {
        let size = u64::try_from(body.encode_utf16().count()).unwrap_or(u64::MAX);
        let input = json!({"id":self.summary.id,"path":path});
        definition::resource(&input, &mut |_, _| Ok(json!(size))).map_err(SkillError::fault)?;
        self.resources.insert(path.into(), body.into());
        self.resource_manifest.retain(|item| item.path != path);
        self.resource_manifest.push(ResourceSummary {
            path: path.into(),
            size_bytes: None,
            size_chars: Some(size),
        });
        self.resource_manifest.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(self)
    }

    /// Read an inline resource. File resources are obtained from their provider.
    pub fn read_resource(&self, path: &str) -> Option<&str> {
        self.resources.get(path).map(String::as_str)
    }

    pub(crate) fn loaded(value: &Value) -> Result<Self, SkillError> {
        let skill = Self {
            summary: serde_json::from_value(value.clone())?,
            instructions: value
                .get("instructions")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            resource_manifest: serde_json::from_value(
                value.get("resourceManifest").cloned().unwrap_or_else(|| json!([])),
            )?,
            resources: BTreeMap::new(),
        };
        skill.validate()?;
        Ok(skill)
    }

    fn validate(&self) -> Result<(), SkillError> {
        self.summary.validate()?;
        check(
            &self.summary.id,
            "instructions",
            &self.instructions,
            MAX_SKILL_INSTRUCTIONS_CHARS,
        )
    }
}

impl SkillSummary {
    /// Validate discovered metadata before allowlist filtering and duplicate removal.
    pub fn validate_candidate(&self) -> Result<(), SkillError> {
        let label = format!("skill from provider '{}'", self.provider);
        validation::dispatch("identity", &json!({"id":self.id,"label":label})).map_err(SkillError::fault)?;
        for (key, max, _) in definition::candidate_fields() {
            let value = match key {
                "name" => Some(&self.name),
                "description" => Some(&self.description),
                "source" => Some(&self.source),
                "provider" => Some(&self.provider),
                _ => self.when_to_use.as_ref(),
            };
            if let Some(value) = value {
                check(&self.id, key, value, u64::from(max))?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<(), SkillError> {
        validation::dispatch("identity", &json!({"id":self.id,"label":"skill"})).map_err(SkillError::fault)?;
        check(&self.id, "name", &self.name, MAX_SKILL_NAME_CHARS)?;
        check(&self.id, "description", &self.description, MAX_SKILL_DESCRIPTION_CHARS)?;
        if let Some(hint) = &self.when_to_use {
            check(&self.id, "whenToUse", hint, MAX_SKILL_WHEN_TO_USE_CHARS)?;
        }
        Ok(())
    }
}

fn check(id: &str, key: &str, text: &str, max: u64) -> Result<(), SkillError> {
    let non_empty = !text.trim_matches(crate::code_mode::js_space).is_empty();
    let fact = json!({"length":text.encode_utf16().count(),"nonEmpty":non_empty});
    definition::text(
        &fact,
        &format!("skill '{id}' {key}"),
        u32::try_from(max).ok(),
        key == "instructions",
    )
    .map(|_| ())
    .map_err(SkillError::fault)
}

/// Ordered catalog. A failed refresh leaves the prior definitions and activations intact.
pub struct SkillCatalog {
    summaries: Vec<SkillSummary>,
    entries: HashMap<String, Skill>,
    active: Vec<String>,
}

impl SkillCatalog {
    /// Admit at most 1024 summaries and 4 MiB of serialized metadata by default.
    pub fn new(skills: impl IntoIterator<Item = Skill>) -> Result<Self, SkillError> {
        Self::with_limits(
            skills,
            super::catalog_operations::MAX_ENTRIES,
            super::catalog_operations::MAX_BYTES,
        )
    }

    /// Reject a duplicate identity or a catalog above either explicit limit.
    pub fn with_limits(skills: impl IntoIterator<Item = Skill>, count: u32, bytes: u32) -> Result<Self, SkillError> {
        if count == 0 || bytes == 0 {
            return Err(SkillError("Skill catalog limits must be positive".into()));
        }
        let mut admission = SkillCatalogAdmission::new(f64::from(count), f64::from(bytes), true);
        let mut summaries = Vec::new();
        let mut entries = HashMap::new();
        let mut ids = HashMap::new();
        for skill in skills {
            skill.validate()?;
            let key = &skill.summary.id;
            let number = u32::try_from(ids.len()).map_err(|_| SkillError("Too many skills".into()))?;
            let id = *ids.entry(key.clone()).or_insert(number);
            let size = serde_json::to_vec(&skill.summary)?.len();
            match admission.commit(id, u32::try_from(size).map_or(f64::INFINITY, f64::from), false) {
                CatalogDecision::Accept => {}
                CatalogDecision::Skip => continue,
                CatalogDecision::CountLimit => {
                    return Err(SkillError(format!("skill catalog exceeds {count} entries")));
                }
                CatalogDecision::ByteLimit => {
                    return Err(SkillError(format!("skill catalog exceeds {bytes} serialized bytes")));
                }
                CatalogDecision::Duplicate => return Err(SkillError(format!("duplicate skill '{key}'"))),
            }
            summaries.push(skill.summary.clone());
            entries.insert(key.clone(), skill);
        }
        Ok(Self {
            entries,
            summaries,
            active: Vec::new(),
        })
    }

    /// Metadata in registration order.
    pub fn summaries(&self) -> &[SkillSummary] {
        &self.summaries
    }

    /// Return a definition without activating it.
    pub fn load(&self, id: &str) -> Option<&Skill> {
        self.entries.get(id)
    }

    /// Activate the requested definition once. Missing identities do not change state.
    pub fn activate(&mut self, id: &str) -> Option<&Skill> {
        let skill = self.entries.get(id)?;
        if !self.is_activated(id) {
            self.active.push(id.into());
        }
        Some(skill)
    }

    /// Check whether this revision is active.
    pub fn is_activated(&self, id: &str) -> bool {
        self.active.iter().any(|active| active == id)
    }

    /// Active summaries in activation order.
    pub fn activated_summaries(&self) -> Vec<&SkillSummary> {
        self.active
            .iter()
            .filter_map(|id| self.load(id).map(|skill| &skill.summary))
            .collect()
    }

    /// Publish a replacement catalog. Only unchanged skills remain active.
    pub fn replace(&mut self, mut next: Self) {
        use crate::skill_activation::{ActivationTransition, skill_activation_transition};
        next.active = self
            .active
            .iter()
            .filter(|id| {
                let current = next.load(id);
                skill_activation_transition(current.is_some(), current == self.load(id))
                    == ActivationTransition::Activate
            })
            .cloned()
            .collect();
        *self = next;
    }
}
