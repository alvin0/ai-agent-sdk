//! Private adapters with optional pinning and an independent replay identity.
use super::{Candidate, Error, Failover, FailoverPolicy, Group, Model};
use crate::{composition::registry::ProviderInfo, runtime::Discovery};
use std::{sync::Arc, time::Duration};

/// One physical provider. The logical model passes through unless explicitly pinned.
pub struct FailoverMember {
    pub(super) provider: String,
    pub(super) model: Option<String>,
    pub(super) client: Arc<dyn Model>,
    pub(super) id: Option<String>,
}

impl FailoverMember {
    /// Use a private provider with its own route as the default member id.
    pub fn new(provider: impl Into<String>, adapter: impl Model + 'static) -> Self {
        Self::shared(provider, Arc::new(adapter))
    }

    /// Use an existing provider instance without sharing a failover cooldown table.
    pub fn shared(provider: impl Into<String>, client: Arc<dyn Model>) -> Self {
        Self {
            provider: provider.into(),
            client,
            model: None,
            id: None,
        }
    }

    /// Pin the physical model. Listing still returns all advertised models.
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Give members using the same provider distinct replay and reporting identities.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub(super) fn physical<'a>(&'a self, requested: &'a str) -> &'a str {
        Discovery::target(self.model.as_deref(), requested)
    }
}

impl From<Candidate> for FailoverMember {
    fn from(candidate: Candidate) -> Self {
        Self::shared(candidate.provider, candidate.client).model(candidate.model)
    }
}

impl Failover {
    /// Configure independently named members and an elapsed clock. The policy clock, if set, wins.
    pub fn members(
        members: Vec<FailoverMember>,
        now: impl Fn() -> Duration + Send + Sync + 'static,
        mut policy: FailoverPolicy,
    ) -> Result<Self, Error> {
        if members.is_empty() {
            return Err(Error::config("withFailover requires at least one member"));
        }
        if policy.ids.is_none() {
            policy.ids = Some(
                members
                    .iter()
                    .map(|m| m.id.clone().unwrap_or_else(|| m.provider.clone()))
                    .collect(),
            );
        }
        policy.validate(&members)?;
        Self::configured(members, now, policy)
    }

    /// Public provider name for this group. Defaults to its logical route.
    pub fn provider_info(&self, route: impl Into<String>) -> ProviderInfo {
        let id = route.into();
        let name = self.0.policy.display.clone().unwrap_or_else(|| id.clone());
        ProviderInfo { id, name }
    }
}

impl Group {
    pub(super) fn candidate(&self, index: u32) -> Result<&FailoverMember, Error> {
        usize::try_from(index)
            .ok()
            .and_then(|slot| self.candidates.get(slot))
            .ok_or_else(|| Error::host("missing failover route"))
    }
}
