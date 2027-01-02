//! Read a fresh catalog outside the registration lock.
use super::{AdapterRegistration, Client, ModelRegistry, ProviderInfo, RegistryError, State};
use crate::Model;
pub use crate::core::composition::registry::catalog::{
    CatalogLimits, CatalogSnapshot, CatalogState, ModelInfo, Refresh,
};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::SystemTime,
};

type Pending = Pin<Box<dyn Future<Output = Result<Vec<ModelInfo>, RegistryError>> + Send>>;
pub(super) type Discover = Arc<dyn Fn(String, Refresh) -> Pending + Send + Sync>;

impl ModelRegistry {
    /// Start an empty registry with explicit per-response budgets.
    pub fn with_limits(limits: CatalogLimits) -> Result<Self, RegistryError> {
        Self::with_defaults(limits, Default::default())
    }

    /// Start a registry with adapter metadata defaults and bounds. Explicit model fields win.
    pub fn with_defaults(limits: CatalogLimits, defaults: super::super::ModelDefaults) -> Result<Self, RegistryError> {
        limits.validate()?;
        Ok(Self(Arc::new(Mutex::new(State {
            limits,
            defaults,
            ..State::default()
        }))))
    }

    /// Register generation and discovery together. Each lookup captures the selected
    /// provider and aliases before invoking the callback. No SDK cache is used here.
    pub fn register_with_catalog<P, F, Fut>(
        &self,
        routes: impl IntoIterator<Item = P>,
        model: impl Model + 'static,
        discover: F,
    ) -> Result<AdapterRegistration, RegistryError>
    where
        P: Into<ProviderInfo>,
        F: Fn(String, Refresh) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Vec<ModelInfo>, RegistryError>> + Send + 'static,
    {
        let callback: Discover = Arc::new(move |provider, refresh| Box::pin(discover(provider, refresh)));
        self.bind(
            routes.into_iter().map(Into::into).collect(),
            Arc::new(model),
            Some(callback),
        )
    }

    /// Read the current provider's model list with its normal refresh policy.
    pub async fn list_models(&self, provider: &str) -> Result<Vec<ModelInfo>, RegistryError> {
        self.model_catalog(provider, Refresh::IfStale)
            .await
            .map(|snapshot| snapshot.models)
    }

    /// Request one uncached generation. A provider without discovery advertises no models.
    pub async fn model_catalog(&self, provider: &str, refresh: Refresh) -> Result<CatalogSnapshot, RegistryError> {
        let (info, source, limits, adapter) = {
            let state = self.lock();
            let missing = || RegistryError::missing(provider);
            let slot = state.directory.slot(provider).ok_or_else(missing)?;
            let info = state.directory.info(slot).ok_or_else(missing)?;
            (
                info.clone(),
                state.catalogs.get(&slot).cloned(),
                state.limits,
                state.adapters.get(&slot).cloned(),
            )
        };
        let models = match source {
            Some(discover) => discover(provider.to_owned(), refresh).await?,
            None => {
                let adapter = adapter.ok_or_else(|| RegistryError::missing(provider))?;
                adapter
                    .list_models(provider.to_owned(), crate::Cancel::new())
                    .await
                    .map_err(|e| RegistryError::discovery(e.to_string()))?
                    .into_iter()
                    .map(|item| item.model)
                    .collect()
            }
        };
        CatalogSnapshot::uncached(info, models, SystemTime::now(), limits)
    }

    pub(super) fn bind(
        &self,
        routes: Vec<ProviderInfo>,
        model: Client,
        catalog: Option<Discover>,
    ) -> Result<AdapterRegistration, RegistryError> {
        RegistryError::initial(routes.is_empty())?;
        let mut handle = AdapterRegistration {
            registry: self.clone(),
            model: Some(model),
            owned: Vec::new(),
            catalog,
        };
        handle.publish(routes)?;
        Ok(handle)
    }
}

impl ModelRegistry {
    /// Resolve an explicit id even when it is not listed. Replacing the route during the lookup
    /// affects the next call only. No registry lock is held across provider work.
    pub async fn resolve_model_info(
        &self,
        provider: &str,
        id: &str,
        cancel: crate::Cancel,
    ) -> Result<super::super::ResolvedModelInfo, crate::Error> {
        let (adapter, defaults, bytes) = self.capture(provider)?;
        let metadata = adapter
            .resolve_model(provider.to_owned(), id.to_owned(), cancel)
            .await?;
        metadata.normalize((provider, id), &defaults, bytes)
    }

    /// Resolve once and keep the original adapter even if the registration is later replaced.
    pub async fn prepare_call(
        &self,
        provider: &str,
        id: &str,
        cancel: crate::Cancel,
    ) -> Result<super::super::PreparedAdapterCall, crate::Error> {
        let (adapter, defaults, bytes) = self.capture(provider)?;
        let mut call = adapter.prepare_call(provider.to_owned(), id.to_owned(), cancel).await?;
        call.model = call.model.normalize((provider, id), &defaults, bytes)?;
        Ok(call)
    }

    fn capture(&self, provider: &str) -> Result<(Client, super::super::ModelDefaults, u32), crate::Error> {
        let state = self.lock();
        let adapter = state
            .directory
            .slot(provider)
            .and_then(|slot| state.adapters.get(&slot))
            .ok_or_else(|| {
                let error = RegistryError::missing(provider);
                crate::Error::model(error.code, error.message)
            })?;
        Ok((adapter.clone(), state.defaults.clone(), state.limits.bytes))
    }
}
