//! Shared live registry. A session keeps the model it resolved at open.
pub use crate::core::composition::registry::{ProviderInfo, RegistryError};
use crate::{Model, core::composition::registry::Directory};
use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, MutexGuard, Weak},
};

mod catalog;
mod plugin;
pub use catalog::{CatalogLimits, CatalogSnapshot, CatalogState, ModelInfo, Refresh};
pub use plugin::{PluginError, PluginRegistration, ProviderPlugin, Registrar, Staged};
type Listener = dyn Fn(&ModelRegistry) + Send + Sync;
type Client = Arc<dyn Model>;
pub(super) type Snapshot = HashMap<String, Client>;

#[derive(Default)]
struct State {
    directory: Directory,
    limits: CatalogLimits,
    defaults: super::ModelDefaults,
    catalogs: HashMap<u32, catalog::Discover>,
    plugins: HashMap<String, plugin::Installed>,
    adapters: HashMap<u32, Client>,
    listeners: Vec<Weak<Listener>>,
}

impl State {
    fn listeners(&mut self) -> Vec<Arc<Listener>> {
        self.listeners.retain(|listener| listener.strong_count() > 0);
        self.listeners.iter().filter_map(Weak::upgrade).collect()
    }
}

/// Cloneable live registry for generation models. All clones share updates.
#[derive(Default, Clone)]
pub struct ModelRegistry(Arc<Mutex<State>>);

impl ModelRegistry {
    /// An empty registry with no observers.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Bind one model to all supplied aliases, publishing none on conflict.
    /// The registration stays active until explicitly disposed.
    pub fn register<P: Into<ProviderInfo>>(
        &self,
        routes: impl IntoIterator<Item = P>,
        model: impl Model + 'static,
    ) -> Result<AdapterRegistration, RegistryError> {
        self.bind(routes.into_iter().map(Into::into).collect(), Arc::new(model), None)
    }

    /// Return a snapshot in publication order.
    pub fn providers(&self) -> Vec<ProviderInfo> {
        self.lock().directory.providers().cloned().collect()
    }

    /// Get a model shared by all its aliases, if present.
    pub fn resolve(&self, provider: &str) -> Option<Client> {
        let state = self.lock();
        state.adapters.get(&state.directory.slot(provider)?).cloned()
    }

    // Build every group from one view, without retaining the registry lock
    // while initializing user-provided policies.
    pub(super) fn snapshot(&self) -> Snapshot {
        let state = self.lock();
        state
            .directory
            .providers()
            .filter_map(|info| {
                let slot = state.directory.slot(&info.id)?;
                Some((info.id.clone(), state.adapters.get(&slot)?.clone()))
            })
            .collect()
    }

    /// Subscribe synchronously after publication. Listeners run in subscription order
    /// outside the registry lock. A listener panic does not stop subsequent listeners.
    pub fn on_update(&self, callback: impl Fn(&Self) + Send + Sync + 'static) -> Subscription {
        let listener: Arc<Listener> = Arc::new(callback);
        self.lock().listeners.push(Arc::downgrade(&listener));
        Subscription { _listener: listener }
    }

    fn notify(&self, listeners: Vec<Arc<Listener>>) {
        for listener in listeners {
            let _ = catch_unwind(AssertUnwindSafe(|| listener(self)));
        }
    }
}

/// Keep this value to continue receiving notifications. Drop it to unsubscribe.
#[must_use]
pub struct Subscription {
    _listener: Arc<Listener>,
}

/// Exclusive control over one family of aliases. Dropping the handle leaves registrations in place.
pub struct AdapterRegistration {
    registry: ModelRegistry,
    model: Option<Client>,
    catalog: Option<catalog::Discover>,
    owned: Vec<u32>,
}

impl AdapterRegistration {
    /// Replace all aliases atomically, moving this adapter to the end of the list.
    /// An empty list parks the registration until the next replacement.
    pub fn replace<P: Into<ProviderInfo>>(&mut self, routes: impl IntoIterator<Item = P>) -> Result<(), RegistryError> {
        if self.model.is_none() {
            return Err(RegistryError::disposed());
        }
        self.publish(routes.into_iter().map(Into::into).collect())
    }

    fn publish(&mut self, routes: Vec<ProviderInfo>) -> Result<(), RegistryError> {
        let model = self.model.as_ref().ok_or_else(RegistryError::disposed)?;
        let listeners = {
            let mut state = self.registry.lock();
            let changes = state.directory.replace(&self.owned, routes)?;
            for slot in changes.removed {
                state.adapters.remove(&slot);
                state.catalogs.remove(&slot);
            }
            self.owned = changes.installed;
            state
                .adapters
                .extend(self.owned.iter().map(|slot| (*slot, model.clone())));
            if let Some(source) = &self.catalog {
                state
                    .catalogs
                    .extend(self.owned.iter().map(|slot| (*slot, source.clone())));
            }
            state.listeners()
        };
        self.registry.notify(listeners);
        Ok(())
    }

    /// Remove the registration once. Later disposal calls are harmless.
    pub fn dispose(&mut self) -> Result<(), RegistryError> {
        if self.model.is_some() {
            self.publish(Vec::new())?;
            self.model = None;
            self.catalog = None;
        }
        Ok(())
    }
}
