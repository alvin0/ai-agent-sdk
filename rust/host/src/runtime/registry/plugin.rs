//! Synchronous plugin effects. Only the commit and removal steps hold the registry lock.
use super::{Client, Listener, ModelRegistry, ProviderInfo, RegistryError, State};
pub use crate::core::composition::registry::installation::{PluginError, ProviderPlugin, Staged};
use crate::{
    Model,
    core::{
        composition::registry::installation::Staging,
        runtime::plugin::{self, Action},
    },
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, MutexGuard},
};

type Cleanup = Box<dyn FnOnce() -> Result<(), String> + Send>;

/// Only available during setup. A failed setup publishes no staged adapters.
pub struct Registrar<'a> {
    registry: &'a ModelRegistry,
    staging: Staging<Client>,
    cleanup: Option<Cleanup>,
}

impl Registrar<'_> {
    /// Reserve all aliases for one adapter without notifying observers.
    pub fn register<P: Into<ProviderInfo>>(
        &mut self,
        routes: impl IntoIterator<Item = P>,
        model: impl Model + 'static,
    ) -> Result<Staged, RegistryError> {
        let routes = routes.into_iter().map(Into::into).collect();
        let model: Client = Arc::new(model);
        let state = self.registry.lock();
        self.staging.register(&state.directory, routes, model.clone())
    }

    /// Validate a replacement before releasing any existing alias. An empty replacement
    /// releases every alias and leaves the staged handle usable until setup ends.
    pub fn replace<P: Into<ProviderInfo>>(
        &mut self,
        key: &Staged,
        routes: impl IntoIterator<Item = P>,
    ) -> Result<(), RegistryError> {
        let routes = routes.into_iter().map(Into::into).collect();
        self.staging.replace(&self.registry.lock().directory, key, routes)
    }

    /// Withdraw a staged adapter.
    pub fn dispose(&mut self, key: &Staged) {
        self.staging.dispose(key);
    }

    /// Set the optional cleanup to call after removal or a failed commit check.
    /// The most recent callback replaces any earlier one.
    pub fn cleanup(&mut self, action: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.cleanup = Some(Box::new(action));
    }
}

pub(super) struct Installed {
    slots: Vec<u32>,
    cleanup: Option<Cleanup>,
}

fn cleanup(callback: Option<Cleanup>) -> Option<String> {
    let action = callback?;
    catch_unwind(AssertUnwindSafe(action))
        .unwrap_or_else(|_| Err("plugin cleanup panicked".into()))
        .err()
}

/// Control of an installed provider plugin. Drop leaves the plugin installed.
pub struct PluginRegistration {
    registry: ModelRegistry,
    id: String,
    active: bool,
}

impl PluginRegistration {
    /// ID of the installed plugin.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Remove owned routes before notifying listeners and running cleanup. Only runs once.
    pub fn dispose(&mut self) -> Result<(), PluginError> {
        if !std::mem::take(&mut self.active) {
            return Ok(());
        }
        let withdraw = || {
            let mut state = self.registry.lock();
            let Some(entry) = state.plugins.remove(&self.id) else {
                return Ok(Default::default());
            };
            let changes = state
                .directory
                .replace(&entry.slots, Vec::new())
                .map_err(|error| PluginError::setup(&self.id, error))?;
            let released: Vec<_> = changes
                .removed
                .iter()
                .filter_map(|id| state.adapters.remove(id))
                .collect();
            Ok::<_, PluginError>((released, entry.cleanup, state.listeners()))
        };
        // Release the last client references outside the registry lock, after cleanup.
        let mut released = Vec::new();
        let mut callback = None;
        let mut listeners = Vec::new();
        plugin::uninstall(|action| {
            match action {
                Action::Remove => {
                    let (clients, cleanup, updates) = withdraw()?;
                    released.extend(clients);
                    callback = cleanup;
                    listeners = updates;
                }
                Action::Notify => self.registry.notify(std::mem::take(&mut listeners)),
                Action::Cleanup => {
                    return cleanup(callback.take()).map_or(Ok(()), |e| Err(PluginError::cleanup(&self.id, e)));
                }
                _ => {}
            }
            Ok(())
        })
    }
}

struct Transaction<'a> {
    registry: &'a ModelRegistry,
    id: &'a str,
    stage: Registrar<'a>,
    state: Option<MutexGuard<'a, State>>,
    rows: Vec<ProviderInfo>,
    clients: Vec<Client>,
    listeners: Vec<Arc<Listener>>,
}

impl Transaction<'_> {
    fn prepare(&mut self) -> Result<(), PluginError> {
        (self.rows, self.clients) = std::mem::take(&mut self.stage.staging).into_rows();
        let state = self.registry.lock();
        if state.plugins.contains_key(self.id) {
            let reason = RegistryError::setup("plugin id taken during setup");
            return Err(PluginError::rollback(self.id, reason, None));
        }
        let validation = state.directory.validate(&[], &self.rows);
        if let Err(error) = validation {
            return Err(PluginError::rollback(self.id, error, None));
        }
        self.state = Some(state);
        Ok(())
    }

    fn commit(&mut self) -> Result<(), PluginError> {
        let mut state = self
            .state
            .take()
            .ok_or_else(|| PluginError::setup(self.id, RegistryError::setup("missing prepared plugin registration")))?;
        let changes = state
            .directory
            .replace(&[], std::mem::take(&mut self.rows))
            .map_err(|error| PluginError::rollback(self.id, error, None))?;
        state
            .adapters
            .extend(changes.installed.iter().copied().zip(self.clients.drain(..)));
        let entry = Installed {
            slots: changes.installed,
            cleanup: self.stage.cleanup.take(),
        };
        state.plugins.insert(self.id.to_owned(), entry);
        self.listeners = state.listeners();
        Ok(())
    }
}

impl ModelRegistry {
    /// Install a plugin and publish all its adapters with one update notification.
    /// Setup and optional cleanup run synchronously without the registry lock.
    pub fn install(
        &self,
        plugin: ProviderPlugin,
        setup: impl FnOnce(&mut Registrar<'_>) -> Result<(), RegistryError>,
    ) -> Result<PluginRegistration, PluginError> {
        plugin.validate(self.lock().plugins.contains_key(&plugin.id))?;
        let id = plugin.id;
        let mut transaction = Transaction {
            registry: self,
            id: &id,
            stage: Registrar {
                registry: self,
                staging: Staging::new(),
                cleanup: None,
            },
            state: None,
            rows: Vec::new(),
            clients: Vec::new(),
            listeners: Vec::new(),
        };
        let mut configure = Some(setup);
        let mut rollback = None;
        let result: Result<(), PluginError> = plugin::install(|action| {
            match action {
                Action::Setup => {
                    let start = configure
                        .take()
                        .ok_or_else(|| PluginError::setup(&id, RegistryError::setup("duplicate setup")))?;
                    catch_unwind(AssertUnwindSafe(|| start(&mut transaction.stage)))
                        .unwrap_or_else(|_| Err(RegistryError::setup("plugin setup panicked")))
                        .map_err(|error| PluginError::setup(&id, error))?;
                }
                Action::Prepare => transaction.prepare()?,
                Action::Rollback => rollback = cleanup(transaction.stage.cleanup.take()),
                Action::Commit => transaction.commit()?,
                Action::Notify => self.notify(std::mem::take(&mut transaction.listeners)),
                _ => {}
            }
            Ok(())
        });
        if let Err(mut error) = result {
            error.cleanup = rollback;
            return Err(error);
        }
        drop(transaction);
        Ok(PluginRegistration {
            registry: self.clone(),
            id,
            active: true,
        })
    }
}
