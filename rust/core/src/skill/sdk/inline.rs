//! Inline declarations and their published resource metadata.
use super::{ResourceSummary, Skill, SkillError, definition};
use crate::skill::manifest::{Manifest, Origin, compare_labels};
use crate::skill::validation;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How to interpret resource paths. Inline skills have no base by default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum SkillResourceBase {
    /// Files relative to a directory.
    Directory(String),
    /// Resources relative to a URL.
    Url(String),
    /// Identifier interpreted by the application.
    Opaque(String),
}

impl SkillResourceBase {
    /// The location as supplied by the provider.
    pub fn value(&self) -> &str {
        match self {
            Self::Directory(value) | Self::Url(value) | Self::Opaque(value) => value,
        }
    }
}

/// Validate a kebab-case skill identity independently of a catalog.
pub fn validate_skill_id(id: &str) -> Result<(), SkillError> {
    validation::dispatch("identity", &json!({"id":id,"label":"skill"}))
        .map(|_| ())
        .map_err(SkillError::fault)
}

/// Require a normalized, relative, slash-separated resource path.
pub fn validate_skill_resource_path(path: &str, skill_id: &str) -> Result<(), SkillError> {
    let label = format!("skill '{skill_id}'");
    validation::dispatch(
        "path",
        &json!({"path":path,"length":path.encode_utf16().count(),"label":label}),
    )
    .map(|_| ())
    .map_err(SkillError::fault)
}

impl ResourceSummary {
    /// Advertise a path. Both sizes are unknown by default.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            size_bytes: None,
            size_chars: None,
        }
    }

    /// Set the size in bytes, absent by default.
    pub fn size_bytes(mut self, bytes: u64) -> Self {
        self.size_bytes = Some(bytes);
        self
    }

    /// Set the size in UTF-16 code units, absent by default.
    pub fn size_chars(mut self, units: u64) -> Self {
        self.size_chars = Some(units);
        self
    }

    pub(crate) fn embedded(path: String, units: u64) -> Self {
        Self::new(path).size_chars(units)
    }

    pub(super) fn validate(&self, id: &str) -> Result<(), SkillError> {
        validate_skill_resource_path(&self.path, id)?;
        for (field, value) in [("sizeBytes", self.size_bytes), ("sizeChars", self.size_chars)] {
            if let Some(value) = value {
                definition::validate_size(id, &self.path, field, &json!(value)).map_err(SkillError::fault)?;
            }
        }
        Ok(())
    }
}

impl Skill {
    /// Give the model a selection hint. Absent by default.
    pub fn when_to_use(mut self, hint: impl Into<String>) -> Self {
        self.summary.when_to_use = Some(hint.into());
        self
    }

    /// Control automatic selection. Enabled by default.
    pub fn model_invocable(mut self, enabled: bool) -> Self {
        self.summary.invocation.model_invocable = enabled;
        self
    }

    /// Control explicit invocation. Enabled by default.
    pub fn user_invocable(mut self, enabled: bool) -> Self {
        self.summary.invocation.user_invocable = enabled;
        self
    }

    /// Set the origin label. Defaults to runtime.
    pub fn source(mut self, source: impl Into<String>) -> Self {
        self.summary.source = source.into();
        self
    }

    /// Set the owning provider label. Defaults to inline.
    pub fn provider(mut self, provider: impl Into<String>) -> Self {
        self.summary.provider = provider.into();
        self
    }

    /// Set the location for relative resources. None by default.
    pub fn resource_base(mut self, base: SkillResourceBase) -> Self {
        self.summary.resource_base = Some(base);
        self
    }

    /// Set a provider-native location. Absent by default.
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Set application-defined JSON metadata. Absent by default.
    pub fn metadata(mut self, fields: impl IntoIterator<Item = (String, Value)>) -> Self {
        self.metadata = Some(fields.into_iter().collect());
        self
    }

    /// Replace the advertised paths. Embedded resources always take precedence.
    pub fn manifest(mut self, declared: impl IntoIterator<Item = ResourceSummary>) -> Result<Self, SkillError> {
        let embedded = self.resources.iter().map(|(path, text)| {
            let size = u64::try_from(text.encode_utf16().count()).unwrap_or(u64::MAX);
            ResourceSummary::embedded(path.clone(), size)
        });
        self.resource_manifest = merge(&self.summary.id, declared, embedded)?;
        Ok(self)
    }
    /// Borrow the embedded text by resource path. Empty by default.
    pub fn resources(&self) -> &std::collections::BTreeMap<String, String> {
        &self.resources
    }
}

pub(super) fn merge(
    id: &str,
    declared: impl IntoIterator<Item = ResourceSummary>,
    embedded: impl IntoIterator<Item = ResourceSummary>,
) -> Result<Vec<ResourceSummary>, SkillError> {
    let mut plan = Manifest::default();
    let mut entries = Vec::new();

    for entry in declared {
        entry.validate(id)?;
        if !plan.declare(&entry.path) {
            return Err(SkillError(Manifest::duplicate(id, &entry.path)));
        }
        entries.push(entry);
    }
    let embedded: Vec<_> = embedded.into_iter().collect();
    for (index, resource) in embedded.iter().enumerate() {
        plan.embed(index, &resource.path);
    }
    let mut rows: Vec<_> = plan
        .rows()
        .into_iter()
        .filter_map(|row| match row {
            Origin::Declared(i) => entries.get(i),
            Origin::Embedded(i) => embedded.get(i),
        })
        .cloned()
        .collect();
    rows.sort_by(|a, b| compare_labels(&a.path, &b.path));
    Ok(rows)
}
