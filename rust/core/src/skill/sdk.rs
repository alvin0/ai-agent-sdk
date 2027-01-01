//! Skill definitions and ordered catalog admission independent of the application host.
mod inline;
use super::definition;
use crate::skills::{CatalogDecision, SkillCatalogAdmission};
pub use inline::{SkillResourceBase, validate_skill_id, validate_skill_resource_path};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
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
    /// Origin for relative paths. Absent for ordinary inline skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_base: Option<SkillResourceBase>,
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
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Skill {
    kind: &'static str,
    /// Discovery metadata for this definition.
    #[serde(flatten)]
    pub summary: SkillSummary,
    /// Complete instructions, loaded on activation for external skills.
    pub instructions: String,
    /// Available resource paths, empty by default.
    pub resource_manifest: Vec<ResourceSummary>,
    resources: BTreeMap<String, String>,
    /// Provider-native location, absent by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// User-supplied JSON metadata, absent by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<BTreeMap<String, Value>>,
}

impl Skill {
    /// Define an inline skill. Both invocation modes are enabled by default.
    /// Text and identity are validated together on catalog admission.
    pub fn new(id: &str, description: &str, instructions: &str) -> Self {
        let [(_, source), (_, provider)] = super::DEFAULT_ORIGINS;
        Self {
            kind: super::INLINE_KIND,
            path: None,
            metadata: None,
            summary: SkillSummary {
                resource_base: None,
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
        let next = ResourceSummary::embedded(path.into(), size);
        self.resource_manifest = inline::merge(&self.summary.id, self.resource_manifest, [next])?;
        Ok(self)
    }

    /// Read an inline resource. File resources are obtained from their provider.
    pub fn read_resource(&self, path: &str) -> Option<&str> {
        self.resources.get(path).map(String::as_str)
    }

    pub(crate) fn loaded(value: &Value) -> Result<Self, SkillError> {
        let skill = Self {
            kind: super::INLINE_KIND,
            summary: SkillSummary::deserialize(value)?,
            path: value.get("path").and_then(Value::as_str).map(String::from),
            metadata: value.get("metadata").map(BTreeMap::deserialize).transpose()?,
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

    /// Validate a full definition using the same field bounds as catalog admission.
    pub fn validate(&self) -> Result<(), SkillError> {
        let row = &self.summary;
        validate_skill_id(&row.id)?;
        let texts = [
            Some(&row.name),
            Some(&row.description),
            row.when_to_use.as_ref(),
            Some(&self.instructions),
        ];
        for ((field, max, _), value) in definition::TEXT_FIELDS.into_iter().zip(texts) {
            if let Some(value) = value {
                check(&row.id, field, value, Some(max))?;
            }
        }
        let origins = [
            Some(row.source.as_str()),
            Some(row.provider.as_str()),
            self.path.as_deref(),
            row.resource_base.as_ref().map(SkillResourceBase::value),
        ];
        for (field, value) in definition::ORIGIN_FIELDS.into_iter().zip(origins) {
            if let Some(value) = value {
                check(&row.id, field, value, None)?;
            }
        }
        for resource in &self.resource_manifest {
            resource.validate(&row.id)?;
        }
        Ok(())
    }

    pub(super) fn size(&self) -> Result<f64, SkillError> {
        let bytes = if self.metadata.is_some() {
            let mut encoded = String::new();
            crate::js_json::write_value(&serde_json::to_value(self)?, &mut encoded, crate::js_json::js_number);
            encoded.len()
        } else {
            serde_json::to_vec(self)?.len()
        };
        Ok(u32::try_from(bytes).map_or(f64::INFINITY, f64::from))
    }
}

impl SkillSummary {
    /// Validate each field against discovery limits. For an external owner use validate_candidate_for.
    pub fn validate_candidate(&self) -> Result<(), SkillError> {
        self.validate_candidate_for(&self.provider)
            .map_err(|error| SkillError(error.to_string()))
    }
}

pub(super) fn check(id: &str, key: &str, text: &str, max: Option<u64>) -> Result<(), SkillError> {
    let non_empty = !text.trim_matches(crate::code_mode::js_space).is_empty();
    let fact = json!({"length":text.encode_utf16().count(),"nonEmpty":non_empty});
    definition::text(&fact, &format!("skill '{id}' {key}"), max, key == "instructions")
        .map(|_| ())
        .map_err(SkillError::fault)
}

/// Ordered catalog. A failed refresh leaves the prior definitions and activations intact.
pub struct SkillCatalog {
    summaries: Vec<SkillSummary>,
    pub(super) entries: HashMap<String, Skill>,
    pub(super) active: BTreeSet<String>,
}

impl SkillCatalog {
    /// Admit at most 1024 skills and 4 MiB of serialized definitions by default.
    pub fn new(skills: impl IntoIterator<Item = Skill>) -> Result<Self, SkillError> {
        Self::with_limits(
            skills,
            super::catalog_operations::MAX_ENTRIES,
            super::catalog_operations::MAX_BYTES,
        )
    }

    /// Reject a duplicate identity or a catalog above either explicit limit.
    pub fn with_limits(skills: impl IntoIterator<Item = Skill>, count: u32, bytes: u32) -> Result<Self, SkillError> {
        let limit = |name, value| {
            super::catalog_operations::catalog_limit(name, Some(f64::from(value))).map_err(SkillError::fault)
        };
        let mut admission =
            SkillCatalogAdmission::new(limit("maxSkills", count)?, limit("maxCatalogBytes", bytes)?, true);
        let mut summaries = Vec::new();
        let mut entries = HashMap::new();
        let mut ids = HashMap::new();
        for skill in skills {
            skill.validate()?;
            let key = &skill.summary.id;
            let number = u32::try_from(ids.len()).map_err(|_| SkillError("Too many skills".into()))?;
            let id = *ids.entry(key.clone()).or_insert(number);
            let status = admission.commit(id, skill.size()?, false);
            match status {
                CatalogDecision::Accept => {}
                CatalogDecision::Skip => continue,
                CatalogDecision::Duplicate => return Err(SkillError(format!("duplicate skill '{key}'"))),
                _ => return Err(SkillError(admission.limit_message(status))),
            }
            summaries.push(skill.summary.clone());
            entries.insert(key.clone(), skill);
        }
        summaries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Self {
            entries,
            summaries,
            active: BTreeSet::new(),
        })
    }

    /// Metadata in skill id order.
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
            self.active.insert(id.into());
        }
        Some(skill)
    }

    /// Check whether this revision is active.
    pub fn is_activated(&self, id: &str) -> bool {
        self.active.contains(id)
    }

    /// Active summaries in skill id order.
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
