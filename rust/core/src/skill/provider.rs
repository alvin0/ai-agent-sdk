//! Provider-backed catalogs. Refreshes publish atomically, with no locks held across application work.
mod config;
mod errors;
mod saved;
pub use config::AgentSkills;
pub(crate) use saved::Restore;
pub use saved::{NamedSkill, SavedSkill, SavedSkills};
pub(crate) mod identity;
mod lookup;
mod publish;
mod queue;
mod revision;
mod sources;
mod types;
pub(crate) mod validate;
use super::{
    catalog_operations::{MAX_BYTES, MAX_ENTRIES, catalog_limit},
    sdk::{ResourceSummary, Skill, SkillCatalog, SkillError, SkillSummary},
};
use crate::run_engine::agent::Cancel;
use errors::ResultOf;
pub use errors::{SkillCatalogError, SkillIdentityConflict};
use sources::Source;
use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, Mutex, MutexGuard},
};
pub use types::*;

type Entries = BTreeMap<String, Arc<Entry>>;
type Observer = Arc<dyn Fn(SkillCatalogDiagnostic) + Send + Sync>;

struct Entry {
    source: usize,
    summary: SkillSummary,
    handle: Handle,
}

enum Handle {
    Direct(Arc<Skill>),
    Candidate(SkillCandidate),
    Reference(SkillReference),
}

struct Activation {
    manifest: Vec<ResourceSummary>,
    saved: Option<ActivatedSkillSnapshot>,
}

#[derive(Default)]
struct Catalog {
    discovered: bool,
    entries: Entries,
    active: BTreeMap<String, Activation>,
}

struct Inner {
    config: SkillCatalogBuilder,
    calls: queue::Queue,
    current: Mutex<Catalog>,
}

/// Catalog shared by a conversation and its controls. Clones share published revisions and activations.
#[derive(Clone)]
pub struct RuntimeSkillCatalog {
    inner: Arc<Inner>,
    options: SkillLookupOptions,
}

/// Configure inline and provider-backed sources in discovery order.
#[derive(Clone)]
pub struct SkillCatalogBuilder {
    sources: Vec<Source>,
    allowed: Option<Vec<String>>,
    maximum: u32,
    bytes: u32,
    strict: bool,
    observer: Option<Observer>,
}

impl SkillCatalog {
    /// Start an empty provider-backed catalog. The default limits also apply to direct definitions.
    pub fn builder() -> SkillCatalogBuilder {
        SkillCatalogBuilder {
            sources: Vec::new(),
            allowed: None,
            maximum: MAX_ENTRIES,
            bytes: MAX_BYTES,
            strict: false,
            observer: None,
        }
    }
}

impl SkillCatalogBuilder {
    fn needs_discovery(&self) -> bool {
        super::discovery::needs_discovery(self.allowed.is_some(), || {
            Ok::<bool, std::convert::Infallible>(self.sources.iter().any(|s| s.id().is_some()))
        })
        .unwrap_or(false)
    }
    /// Install a definition available even before discovery.
    pub fn skill(mut self, skill: Skill) -> Self {
        self.sources.push(Source::Inline(Arc::new(skill)));
        self
    }
    /// Register a provider that loads directly from candidates.
    pub fn provider(mut self, provider: impl SkillProvider) -> Self {
        self.sources.push(Source::provider(provider));
        self
    }
    /// Register a provider that can restore references in another session.
    pub fn plugin(mut self, plugin: impl SkillProviderPlugin) -> Self {
        self.sources.push(Source::plugin(plugin));
        self
    }
    /// Restrict the catalog. An empty list disables discovery. Unrestricted by default.
    pub fn allowed_skill_ids(mut self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.allowed = Some(ids.into_iter().map(Into::into).collect());
        self
    }
    /// Maximum definitions, default 1024. The count must be positive.
    pub fn max_skills(mut self, maximum: u32) -> Self {
        self.maximum = maximum;
        self
    }
    /// Serialized catalog budget, default 4 MiB. The limit must be positive.
    pub fn max_catalog_bytes(mut self, bytes: u32) -> Self {
        self.bytes = bytes;
        self
    }
    /// Stop discovery on the first rejected candidate. Defaults to false.
    pub fn strict_candidates(mut self, strict: bool) -> Self {
        self.strict = strict;
        self
    }
    /// Observe candidate rejections. By default no listener is installed.
    pub fn on_diagnostic(mut self, listener: impl Fn(SkillCatalogDiagnostic) + Send + Sync + 'static) -> Self {
        self.observer = Some(Arc::new(listener));
        self
    }
    /// Capture provider identities and check budgets before any provider is called.
    pub fn build(self) -> ResultOf<RuntimeSkillCatalog> {
        use super::sdk::validate_skill_id;
        for (name, count) in [("maxSkills", self.maximum), ("maxCatalogBytes", self.bytes)] {
            catalog_limit(name, Some(f64::from(count))).map_err(SkillError::fault)?;
        }
        let mut scope = identity::Providers::default();
        for (index, source) in self.sources.iter().enumerate() {
            if let Some(id) = source.id() {
                scope.register(id, index)?;
            }
            if let Source::Inline(skill) = source {
                skill.validate()?;
            }
        }
        let mut ids = super::catalog_operations::Allowed::default();
        for id in self.allowed.iter().flatten() {
            validate_skill_id(id)?;
            ids.insert(id).map_err(SkillError)?;
        }
        let entries = publish::Refresh::direct(&self)?;
        let current = Mutex::new(Catalog {
            entries,
            ..Default::default()
        });
        let inner = Arc::new(Inner {
            config: self,
            current,
            calls: queue::Queue::default(),
        });
        Ok(RuntimeSkillCatalog {
            inner,
            options: SkillLookupOptions::default(),
        })
    }
}

impl RuntimeSkillCatalog {
    pub(super) fn inline(catalog: SkillCatalog) -> Self {
        let mut config = SkillCatalog::builder();
        let mut state = Catalog {
            discovered: true,
            ..Default::default()
        };
        for (id, skill) in catalog.entries {
            let source = config.sources.len();
            let skill = Arc::new(skill);
            config.sources.push(Source::Inline(skill.clone()));
            if catalog.active.contains(&id) {
                state.active.insert(
                    id.clone(),
                    Activation {
                        manifest: skill.resource_manifest.clone(),
                        saved: None,
                    },
                );
            }
            let row = Entry {
                source,
                summary: skill.summary.clone(),
                handle: Handle::Direct(skill),
            };
            state.entries.insert(id, Arc::new(row));
        }
        let inner = Arc::new(Inner {
            config,
            current: Mutex::new(state),
            calls: queue::Queue::default(),
        });
        Self {
            inner,
            options: SkillLookupOptions::default(),
        }
    }

    pub(super) fn invocable(&self, id: &str) -> Option<bool> {
        self.current()
            .entries
            .get(id)
            .map(|entry| entry.summary.invocation.model_invocable)
    }
    /// Use this context for subsequent lookups on this handle. Other handles keep their contexts.
    pub fn with_options(mut self, options: SkillLookupOptions) -> Self {
        self.options = options;
        self
    }
    /// Supply a cancellation signal for just this handle. A new catalog has a fresh signal.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.options.cancel = cancel;
        self
    }

    fn current(&self) -> MutexGuard<'_, Catalog> {
        self.inner.current.lock().unwrap_or_else(|error| error.into_inner())
    }

    async fn cancelable<T>(&self, work: impl Future<Output = ResultOf<T>>) -> ResultOf<T> {
        use futures_util::future::{Either, select};
        let cancelled = std::pin::pin!(self.options.cancel.cancelled());
        let work = std::pin::pin!(work);
        match select(cancelled, work).await {
            Either::Left((reason, _)) => Err(SkillCatalogError::Cancelled(reason.to_owned())),
            Either::Right((result, _)) => result,
        }
    }

    /// Published summaries in id order. Direct definitions are visible before discovery.
    pub fn summaries(&self) -> Vec<SkillSummary> {
        self.current()
            .entries
            .values()
            .map(|entry| entry.summary.clone())
            .collect()
    }

    /// Whether this id has an active definition in the current revision.
    pub fn is_activated(&self, id: &str) -> bool {
        self.current().active.contains_key(id)
    }
    /// Snapshot the advertised paths, or none if the skill is inactive.
    pub fn activated_resources(&self, id: &str) -> Option<Vec<ResourceSummary>> {
        self.current().active.get(id).map(|active| active.manifest.clone())
    }
    /// Active summaries in id order.
    pub fn activated_summaries(&self) -> Vec<SkillSummary> {
        let current = self.current();
        let rows = current
            .entries
            .values()
            .map(|row| Ok::<_, std::convert::Infallible>((&row.summary, current.active.contains_key(&row.summary.id))));
        let Ok(active) = super::ownership::active_summaries(rows);
        active.into_iter().cloned().collect()
    }
    /// Snapshot restorable provider activations only. Inline and legacy skills have no portable reference.
    pub fn activated_skill_references(&self) -> Vec<ActivatedSkillSnapshot> {
        self.current()
            .active
            .values()
            .filter_map(|active| active.saved.clone())
            .collect()
    }
    /// Reset the active set without dropping the provider catalog.
    pub fn clear_activations(&self) {
        self.current().active.clear()
    }
}
