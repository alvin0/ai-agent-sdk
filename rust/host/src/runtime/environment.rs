//! Resolve a single application-selected variable on demand. No automatic environment loading.
pub use crate::core::composition::credentials::{ApiKeyRejection, assert_usable_api_key, normalize_api_key};
use crate::{
    Cancel, Error,
    core::{leaf::error_codes, node::auth},
};
use std::future::{Ready, ready};

/// A lazy credential source that never caches or trims the value.
#[derive(Clone)]
pub struct EnvCredential {
    name: String,
    id: String,
}

impl EnvCredential {
    /// Validate the variable name without reading the environment.
    pub fn new(name: impl Into<String>) -> Result<Self, Error> {
        let name = name.into();
        let id = auth::environment_id(&name).map_err(Error::config)?;
        Ok(Self { name, id })
    }

    /// Stable source id. Contains the variable name and never its value.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Resolve the current value in the host process, respecting cancellation before lookup.
    pub fn resolve(&self, cancel: &Cancel) -> Result<String, Error> {
        self.resolve_with(cancel, |name| std::env::var(name).ok())
    }

    /// Use an application-owned environment lookup. Called exactly once unless cancelled.
    pub fn resolve_with(&self, cancel: &Cancel, lookup: impl FnOnce(&str) -> Option<String>) -> Result<String, Error> {
        if let Some(reason) = cancel.reason() {
            return Err(Error::Cancelled {
                reason: reason.to_owned(),
            });
        }
        auth::environment_value(&self.name, lookup(&self.name))
            .map_err(|message| Error::model(error_codes::MISSING_CREDENTIAL, message))
    }

    /// A fresh lookup for each call through HttpModel::named.
    pub fn callback(self) -> impl Fn() -> Ready<Result<String, Error>> + Send + Sync {
        move || ready(self.resolve(&Cancel::new()))
    }
}
