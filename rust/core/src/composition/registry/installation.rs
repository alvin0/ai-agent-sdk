//! Typed plugin staging, independent of the host's adapter and callback types.
use super::{Directory, ProviderInfo, RegistryError};
use crate::{
    leaf::error_codes::{PLUGIN_CLEANUP_FAILED, PLUGIN_INSTALL_FAILED},
    provider_http::policy::js_trim,
    runtime::plugin::{Admission, Name, Rejection},
};
use std::sync::Arc;

/// Identity of a synchronous provider plugin.
#[derive(Clone, Debug)]
pub struct ProviderPlugin {
    /// Unique, nonempty, trimmed plugin name.
    pub id: String,
    /// Label for display.
    pub display_name: String,
    /// Shared provider family. Defaults to the plugin id.
    pub family: Option<String>,
}

impl ProviderPlugin {
    /// Declare a plugin with the default family.
    pub fn new(id: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            display_name: display_name.into(),
            family: None,
        }
    }

    /// Check identity and display metadata before opening the registrar.
    pub fn validate(&self, installed: bool) -> Result<(), PluginError> {
        let name = |value: &str| {
            let trimmed = js_trim(value);
            Name {
                nonempty: !trimmed.is_empty(),
                trimmed: trimmed == value,
            }
        };
        for check in [
            Admission::Identity {
                name: name(&self.id),
                installed,
            },
            Admission::Display {
                nonempty: !js_trim(&self.display_name).is_empty(),
            },
            Admission::Family {
                name: name(self.family.as_deref().unwrap_or(&self.id)),
            },
        ] {
            check.check().map_err(|error| PluginError::admission(&self.id, error))?;
        }
        Ok(())
    }
}

/// Failure of setup, commit validation, or cleanup.
#[derive(Debug)]
pub struct PluginError {
    /// Stable SDK code.
    pub code: &'static str,
    /// Identity of the attempted plugin.
    pub plugin_id: String,
    /// Public diagnostic.
    pub message: String,
    /// Original setup or validation failure, if present.
    pub failure: Option<Box<RegistryError>>,
    /// Cleanup diagnostic, including rollback failure.
    pub cleanup: Option<String>,
}

impl PluginError {
    fn new(id: &str, message: String) -> Self {
        Self {
            code: PLUGIN_INSTALL_FAILED,
            plugin_id: id.to_owned(),
            message,
            failure: None,
            cleanup: None,
        }
    }

    fn admission(id: &str, error: Rejection) -> Self {
        let message = match error {
            Rejection::Plugin(reason) => format!("plugin \"{id}\" {reason}"),
            _ => crate::runtime::plugin::INVALID_ID.to_owned(),
        };
        Self::new(id, message)
    }

    /// Preserve the original setup failure.
    pub fn setup(id: &str, failure: RegistryError) -> Self {
        Self {
            failure: Some(Box::new(failure)),
            ..Self::new(id, format!("plugin \"{id}\" setup failed"))
        }
    }

    /// Report both the invalidated publication and any rollback error.
    pub fn rollback(id: &str, failure: RegistryError, cleanup: Option<String>) -> Self {
        Self {
            failure: Some(Box::new(failure)),
            cleanup,
            ..Self::new(id, format!("plugin \"{id}\" commit validation failed"))
        }
    }

    /// Report cleanup after disposal. The routes stay removed.
    pub fn cleanup(id: &str, error: String) -> Self {
        Self {
            code: PLUGIN_CLEANUP_FAILED,
            cleanup: Some(error),
            ..Self::new(id, format!("plugin \"{id}\" cleanup failed"))
        }
    }
}
impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for PluginError {}

impl RegistryError {
    /// Fail synchronous plugin setup with an application diagnostic.
    pub fn setup(message: impl Into<String>) -> Self {
        Self::new(PLUGIN_INSTALL_FAILED, message)
    }
}

/// A staged registration is only usable with its own registrar.
pub struct Staged(Arc<()>);

struct Entry<T> {
    token: Arc<()>,
    routes: Vec<ProviderInfo>,
    model: T,
}

/// Live registrations belonging to a single unpublished installation.
pub struct Staging<T>(Vec<Entry<T>>);

impl<T> Default for Staging<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

/// An adapter needs a route when it is installed. Replacement may release
/// every alias without disposing the handle, including during setup.
pub(crate) fn check_claim(count: usize, replacing: bool) -> Result<(), RegistryError> {
    RegistryError::initial(count == 0 && !replacing)
}

impl<T> Staging<T> {
    /// Start with no routes.
    pub fn new() -> Self {
        Self::default()
    }

    fn check(
        &self,
        directory: &Directory,
        routes: &[ProviderInfo],
        except: Option<&Staged>,
    ) -> Result<(), RegistryError> {
        check_claim(routes.len(), except.is_some())?;
        for info in routes {
            let occupied = self.0.iter().any(|entry| {
                !except.is_some_and(|key| Arc::ptr_eq(&entry.token, &key.0))
                    && entry.routes.iter().any(|prior| prior.id == info.id)
            });
            if (Admission::Route { occupied }).check().is_err() {
                return Err(RegistryError::new(
                    "DUPLICATE_ADAPTER",
                    format!("an adapter for provider route \"{}\" is already staged", info.id),
                ));
            }
        }
        directory.validate(&[], routes)
    }

    /// Reserve all aliases without publishing them.
    pub fn register(
        &mut self,
        directory: &Directory,
        routes: Vec<ProviderInfo>,
        model: T,
    ) -> Result<Staged, RegistryError> {
        self.check(directory, &routes, None)?;
        let token = Arc::new(());
        self.0.push(Entry {
            token: token.clone(),
            routes,
            model,
        });
        Ok(Staged(token))
    }

    /// Replace an active reservation, validating before mutation.
    pub fn replace(
        &mut self,
        directory: &Directory,
        token: &Staged,
        routes: Vec<ProviderInfo>,
    ) -> Result<(), RegistryError> {
        let position = self.0.iter().position(|entry| Arc::ptr_eq(&token.0, &entry.token));
        if let Err(Rejection::Model { code, message }) = (Admission::Replace {
            open: true,
            active: position.is_some(),
        })
        .check()
        {
            return Err(RegistryError::new(code, message));
        }
        self.check(directory, &routes, Some(token))?;
        if let Some(entry) = position.and_then(|index| self.0.get_mut(index)) {
            entry.routes = routes;
        }
        Ok(())
    }

    /// Remove a reservation before publication. Repeated removal is harmless.
    pub fn dispose(&mut self, token: &Staged) {
        self.0.retain(|entry| !Arc::ptr_eq(&token.0, &entry.token));
    }

    /// Active registrations in setup order, flattened for one atomic publication.
    pub fn into_rows(self) -> (Vec<ProviderInfo>, Vec<T>)
    where
        T: Clone,
    {
        self.0
            .into_iter()
            .flat_map(|entry| entry.routes.into_iter().map(move |info| (info, entry.model.clone())))
            .unzip()
    }
}
