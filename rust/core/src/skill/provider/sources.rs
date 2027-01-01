//! Retain callback handles independently of the published catalog.
use super::super::sdk::{Skill, SkillError};
use super::types::*;
use futures_util::future::BoxFuture;
use std::sync::Arc;

type Call<'a, T> = BoxFuture<'a, Result<T, SkillError>>;

#[derive(Clone)]
pub(super) enum Source {
    Inline(Arc<Skill>),
    Provider(Port<SkillCandidate, Vec<SkillCandidate>>),
    Plugin(Port<SkillReference, SkillCatalogSnapshot>),
}

#[derive(Clone)]
pub(super) struct Port<T, S> {
    pub(super) id: String,
    pub(super) effects: Arc<dyn Effects<T, S>>,
}

pub(super) trait Effects<T, S>: Send + Sync {
    fn list(&self, options: SkillProviderListOptions) -> Call<'_, S>;
    fn load(&self, request: T, options: SkillLookupOptions) -> Call<'_, Option<Skill>>;
    fn direct_reader(&self) -> bool;
    fn read(&self, request: T, path: String, options: SkillLookupOptions) -> Call<'_, Option<String>>;
}

struct Plugin<P>(P);
struct Provider<P>(P);

impl<P: SkillProviderPlugin> Effects<SkillReference, SkillCatalogSnapshot> for Plugin<P> {
    fn list(&self, options: SkillProviderListOptions) -> Call<'_, SkillCatalogSnapshot> {
        Box::pin(self.0.list(options))
    }
    fn load(&self, request: SkillReference, options: SkillLookupOptions) -> Call<'_, Option<Skill>> {
        Box::pin(self.0.load(request, options))
    }
    fn direct_reader(&self) -> bool {
        false
    }
    fn read(&self, request: SkillReference, path: String, options: SkillLookupOptions) -> Call<'_, Option<String>> {
        Box::pin(self.0.read_resource(request, path, options))
    }
}

impl<P: SkillProvider> Effects<SkillCandidate, Vec<SkillCandidate>> for Provider<P> {
    fn list(&self, options: SkillProviderListOptions) -> Call<'_, Vec<SkillCandidate>> {
        Box::pin(self.0.list(options))
    }
    fn load(&self, request: SkillCandidate, options: SkillLookupOptions) -> Call<'_, Option<Skill>> {
        Box::pin(self.0.load(request, options))
    }
    fn direct_reader(&self) -> bool {
        self.0.resource_reader().is_some()
    }
    fn read(&self, request: SkillCandidate, path: String, options: SkillLookupOptions) -> Call<'_, Option<String>> {
        match self.0.resource_reader() {
            Some(reader) => reader.read_resource(request, path, options),
            None => Box::pin(async { Ok(None) }),
        }
    }
}

impl Source {
    pub(super) fn provider(provider: impl SkillProvider) -> Self {
        let id = provider.id().into();
        Self::Provider(Port {
            id,
            effects: Arc::new(Provider(provider)),
        })
    }

    pub(super) fn plugin(plugin: impl SkillProviderPlugin) -> Self {
        let id = plugin.id().into();
        Self::Plugin(Port {
            id,
            effects: Arc::new(Plugin(plugin)),
        })
    }

    pub(super) fn id(&self) -> Option<&str> {
        match self {
            Self::Inline(_) => None,
            Self::Provider(port) => Some(&port.id),
            Self::Plugin(port) => Some(&port.id),
        }
    }
}
