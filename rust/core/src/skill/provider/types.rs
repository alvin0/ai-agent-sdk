//! Application-owned discovery and resource ports.
use super::super::{
    SkillCandidateRejectionReason,
    sdk::{Skill, SkillError, SkillResourceBase, SkillSummary},
};
use crate::run_engine::agent::{Cancel, ToolLogger};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future};

/// Context for a single lookup. A new lookup has no working directory or logger.
#[derive(Clone, Default)]
pub struct SkillLookupOptions {
    /// Current working directory supplied by the session, if any.
    pub cwd: Option<String>,
    /// Signal for this invocation. Uncancelled by default.
    pub cancel: Cancel,
    /// Optional application log callback.
    pub logger: Option<ToolLogger>,
}

/// Discovery context. Providers may use the allowlist as a hint.
#[derive(Clone, Default)]
pub struct SkillProviderListOptions {
    /// Session lookup context.
    pub lookup: SkillLookupOptions,
    /// Identifiers in application order. Unrestricted by default.
    pub allowed_skill_ids: Option<Vec<String>>,
}

/// A discovery record. Bodies and resource text are loaded on demand.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillCandidate {
    /// Public description and permissions.
    #[serde(flatten)]
    pub summary: SkillSummary,
    /// Opaque provider locator. It must be serializable for a restorable provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locator: Option<Value>,
    /// Optional legacy provider path. Absent by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Optional legacy provider metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<BTreeMap<String, Value>>,
}

impl SkillCandidate {
    /// Advertise an id with the same default name and invocation permissions as an inline skill.
    pub fn new(id: &str, description: &str, provider: &str, source: &str) -> Self {
        Self {
            summary: Skill::new(id, description, "")
                .provider(provider)
                .source(source)
                .summary,
            locator: None,
            path: None,
            metadata: None,
        }
    }
    /// Override the title. Defaults to the identifier.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.summary.name = name.into();
        self
    }
    /// Attach a locator to this version of the skill. Absent by default.
    pub fn locator(mut self, value: Value) -> Self {
        self.locator = Some(value);
        self
    }
    /// Set explicit invocation permission. Enabled by default.
    pub fn user_invocable(mut self, allowed: bool) -> Self {
        self.summary.invocation.user_invocable = allowed;
        self
    }
    /// Set permission for automatic use. Enabled by default.
    pub fn model_invocable(mut self, allowed: bool) -> Self {
        self.summary.invocation.model_invocable = allowed;
        self
    }
}

/// Complete result of a plugin list operation.
#[derive(Clone)]
pub struct SkillCatalogSnapshot {
    /// Opaque nonempty version of this list.
    pub revision: String,
    /// Candidate definitions in admission order.
    pub candidates: Vec<SkillCandidate>,
}

impl SkillCatalogSnapshot {
    /// Publish one version and its candidates together.
    pub fn new(revision: impl Into<String>, candidates: impl IntoIterator<Item = SkillCandidate>) -> Self {
        Self {
            revision: revision.into(),
            candidates: candidates.into_iter().collect(),
        }
    }
}

/// Persistable locator supplied to the plugin for a load or resource read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillReference {
    /// Skill identifier.
    pub id: String,
    /// Logical origin of the candidate.
    pub source: String,
    /// Identifier of the owning plugin.
    pub provider: String,
    /// Catalog version at discovery.
    pub catalog_revision: String,
    /// Opaque application data. Absent unless supplied by the plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locator: Option<Value>,
}

/// A persisted activation. Resource roots are checked again before restoration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivatedSkillSnapshot {
    /// The original load request, independent of the discovery order.
    #[serde(flatten)]
    pub reference: SkillReference,
    /// Location used by the loaded definition, if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_base: Option<SkillResourceBase>,
}

/// A rejected discovery record. The catalog emits one event per rejected candidate.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCatalogDiagnostic {
    /// Event name, always skill-candidate-rejected.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// Stable diagnostic code.
    pub code: &'static str,
    /// Owner of the list being examined.
    pub provider_id: String,
    /// Identifier if available, subject to the diagnostic length limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_id: Option<String>,
    /// The failed admission rule.
    pub reason: SkillCandidateRejectionReason,
}

/// Versioned provider. The runtime captures the id and passes back only the selected reference.
pub trait SkillProviderPlugin: Send + Sync + 'static {
    /// Stable provider identity.
    fn id(&self) -> &str;
    /// Discover one revision without loading instruction bodies.
    fn list(
        &self,
        options: SkillProviderListOptions,
    ) -> impl Future<Output = Result<SkillCatalogSnapshot, SkillError>> + Send;
    /// Return no definition when the requested revision is no longer available.
    fn load(
        &self,
        reference: SkillReference,
        options: SkillLookupOptions,
    ) -> impl Future<Output = Result<Option<Skill>, SkillError>> + Send;
    /// Read a resource advertised by this definition. Defaults to no external resources.
    fn read_resource(
        &self,
        _reference: SkillReference,
        _path: String,
        _options: SkillLookupOptions,
    ) -> impl Future<Output = Result<Option<String>, SkillError>> + Send {
        async { Ok(None) }
    }
}

/// Provider that loads by candidate. Use [SkillProviderPlugin] for restorable activations.
pub trait SkillProvider: Send + Sync + 'static {
    /// Stable provider identity.
    fn id(&self) -> &str;
    /// Discover definitions in admission order.
    fn list(
        &self,
        options: SkillProviderListOptions,
    ) -> impl Future<Output = Result<Vec<SkillCandidate>, SkillError>> + Send;
    /// Load a previously listed candidate, or return none if it disappeared.
    fn load(
        &self,
        candidate: SkillCandidate,
        options: SkillLookupOptions,
    ) -> impl Future<Output = Result<Option<Skill>, SkillError>> + Send;
    /// Optional direct reader. Without it the catalog loads embedded resources on demand.
    fn resource_reader(&self) -> Option<&dyn SkillResourceReader> {
        None
    }
}

/// Optional direct access to the resources of a candidate-based provider.
pub trait SkillResourceReader: Send + Sync {
    /// Fetch one advertised path from an active candidate.
    fn read_resource(
        &self,
        candidate: SkillCandidate,
        path: String,
        options: SkillLookupOptions,
    ) -> futures_util::future::BoxFuture<'_, Result<Option<String>, SkillError>>;
}
