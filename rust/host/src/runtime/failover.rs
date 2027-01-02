//! Supply the monotonic clock, private registrars, and cleanup hooks for logical model routes.
use super::{
    FailoverMember, FailoverPolicy, ModelDiscovery, ModelRegistry, ModelTarget, PluginRegistration, ProviderInfo,
    ProviderPlugin, Registrar, RegistryError, ResolvedModelInfo, RuntimeBuilder,
};
use crate::{
    Cancel, Error, Model, ModelRequest, ModelStream,
    core::composition::{
        Failover,
        failover_plugin::{self, DefaultModel, Definition},
    },
};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

/// A single provider backed by an ordered set of private model adapters.
pub struct FailoverModel(Arc<Failover>);

impl FailoverModel {
    /// Use the SDK classification, default cooldowns and a monotonic clock.
    pub fn new(members: impl IntoIterator<Item = FailoverMember>) -> Result<Self, Error> {
        Self::with_policy(members, FailoverPolicy::new())
    }

    /// Configure selection, notifications and optionally the clock.
    pub fn with_policy(
        members: impl IntoIterator<Item = FailoverMember>,
        policy: FailoverPolicy,
    ) -> Result<Self, Error> {
        let epoch = Instant::now();
        Failover::members(members.into_iter().collect(), move || epoch.elapsed(), policy)
            .map(Arc::new)
            .map(Self)
    }

    /// Get the logical identity. The label defaults to the requested route.
    pub fn provider_info(&self, route: impl Into<String>) -> ProviderInfo {
        self.0.provider_info(route)
    }
}

impl Model for FailoverModel {
    fn input_modalities(&self, model: &str) -> Option<&[crate::InputModality]> {
        self.0.input_modalities(model)
    }
    fn list_models(&self, provider: String, cancel: Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        self.0.list_models(provider, cancel)
    }
    fn resolve_model(&self, provider: String, model: String, cancel: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        self.0.resolve_model(provider, model, cancel)
    }
    fn prepare_call(
        self: Arc<Self>,
        provider: String,
        model: String,
        cancel: Cancel,
    ) -> ModelDiscovery<super::PreparedAdapterCall> {
        self.0.prepare_member(provider, model, cancel)
    }
    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.0.stream(request)
    }
}

type Setup = Box<dyn FnOnce(&mut Registrar<'_>) -> Result<(), RegistryError> + Send>;

/// An isolated provider plugin, with one private route used for failover.
pub struct FailoverProviderMember {
    id: Option<String>,
    route: Option<String>,
    model: Option<String>,
    plugin: ProviderPlugin,
    setup: Setup,
}

impl FailoverProviderMember {
    /// Install through a private registrar when the runtime is built.
    pub fn new(
        plugin: ProviderPlugin,
        setup: impl FnOnce(&mut Registrar<'_>) -> Result<(), RegistryError> + Send + 'static,
    ) -> Self {
        Self {
            id: None,
            route: None,
            model: None,
            plugin,
            setup: Box::new(setup),
        }
    }

    /// Override the member id. Defaults to the explicit route or plugin id.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Select a registered alias. Defaults to the plugin's first declared or registered route.
    pub fn route(mut self, route: impl Into<String>) -> Self {
        self.route = Some(route.into());
        self
    }

    /// Pin this provider's model instead of forwarding the logical model.
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    fn install(self, id: String, installed: &mut Vec<PluginRegistration>) -> Result<FailoverMember, Error> {
        let registry = ModelRegistry::new();
        let registration = registry
            .install(self.plugin, self.setup)
            .map_err(|e| Error::config(e.message))?;
        installed.push(registration);
        let providers = registry.providers();
        let route = failover_plugin::select(&id, self.route.as_deref(), None, &providers)?;
        let client = registry
            .resolve(route)
            .ok_or_else(|| Error::host("lost private adapter"))?;
        let member = FailoverMember::shared(route, client).id(id);
        Ok(match self.model {
            Some(model) => member.model(model),
            None => member,
        })
    }
}

/// Public aliases backed by private provider plugins. Members are installed in declaration
/// order and released in reverse on rollback, runtime close or final drop.
pub struct FailoverProvider {
    definition: Definition,
    members: Vec<FailoverProviderMember>,
    policy: FailoverPolicy,
}

impl FailoverProvider {
    /// Start with no members, no model default, and the plugin id as the only route.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            definition: Definition {
                id: id.into(),
                display_name: None,
                routes: None,
                default_model: None,
            },
            members: Vec::new(),
            policy: FailoverPolicy::new(),
        }
    }

    /// Add a private adapter in priority order. At least one is required.
    pub fn member(mut self, member: FailoverProviderMember) -> Self {
        self.members.push(member);
        self
    }

    /// Use the supplied display label instead of the id.
    pub fn display_name(mut self, name: impl Into<String>) -> Self {
        self.definition.display_name = Some(name.into());
        self
    }

    /// Declare the complete list of public aliases. The member routes remain private.
    pub fn routes(mut self, routes: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.definition.routes = Some(routes.into_iter().map(Into::into).collect());
        self
    }

    /// Set the model for the only public alias. With multiple aliases use [Self::default_target].
    pub fn default_model(mut self, id: impl Into<String>) -> Self {
        self.definition.default_model = Some(DefaultModel::Id(id.into()));
        self
    }

    /// Select a model default on one public alias. No default is inferred for other aliases.
    pub fn default_target(mut self, target: ModelTarget) -> Self {
        self.definition.default_model = Some(DefaultModel::Target(target));
        self
    }

    /// Set the cooldown, switch predicate and observer. Defaults to the standard SDK policy.
    pub fn policy(mut self, policy: FailoverPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub(super) fn install(self, builder: &mut RuntimeBuilder, installed: &mut Installed) -> Result<(), Error> {
        let ids: Vec<_> = self
            .members
            .iter()
            .map(|m| failover_plugin::identity(m.id.clone(), m.route.as_deref(), &m.plugin.id))
            .collect();
        let public = self.definition.publish(&ids)?;
        let mut members = Vec::new();
        let groups = installed.0.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner);
        groups.push(Vec::new());
        let registrations = groups
            .last_mut()
            .ok_or_else(|| Error::host("missing provider registrations"))?;
        for (member, id) in self.members.into_iter().zip(ids) {
            members.push(member.install(id, registrations)?);
        }
        let model = Arc::new(FailoverModel::with_policy(
            members,
            self.policy.display_name(public.display),
        )?);
        for route in public.routes {
            builder.models.register(route, model.clone())?;
        }
        builder.defaults.extend(public.target);
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Installed(Mutex<Vec<Vec<PluginRegistration>>>);

impl Installed {
    pub(super) fn close(&self) -> Vec<super::ComponentCloseReport> {
        let registrations = std::mem::take(&mut *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        super::ComponentCloseReport::release(registrations, |mut registration| registration.dispose())
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        self.close();
    }
}

impl RuntimeBuilder {
    /// Add one logical model provider. Setup is deferred until build, with no background tasks.
    pub fn failover_provider(mut self, plugin: FailoverProvider) -> Self {
        self.failovers.push(plugin);
        self
    }
}
