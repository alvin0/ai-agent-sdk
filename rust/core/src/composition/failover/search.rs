//! Resolve and prepare a single physical call without publishing private identities.
use super::{Error, Failover, Group, model_code};
use crate::{
    composition::registry::metadata::{ModelDiscovery, ResolvedModelInfo},
    run_engine::agent::{Cancel, PreparedAdapterCall},
    runtime::{Discovery, discover::Catalog},
};
use std::sync::Arc;

struct Lookup {
    group: Arc<Group>,
    operation: Discovery,
    provider: String,
    requested: String,
    cancel: Cancel,
}

enum Answer {
    List(Vec<ResolvedModelInfo>),
    Resolved(ResolvedModelInfo),
    Ready(PreparedAdapterCall),
}

impl Lookup {
    fn new(group: &Failover, operation: Discovery, provider: String, cancel: Cancel) -> Self {
        Self {
            group: group.0.clone(),
            operation,
            provider,
            requested: String::new(),
            cancel,
        }
    }

    async fn run(self) -> Result<Option<Answer>, Error> {
        let now = self.group.now();
        let order = self.group.routes().order(now);
        self.operation.search(order, &self).await
    }

    fn rebase(&self, entry: &mut ResolvedModelInfo) {
        let (provider, id) = self.operation.rebase(&self.provider, &self.requested);
        entry.model.provider.clone_from(provider);
        if let Some(id) = id {
            entry.model.id.clone_from(id);
        }
    }
}

impl Catalog for Lookup {
    type Answer = Answer;
    type Error = Error;

    async fn read(&self, index: u32) -> Result<Option<Answer>, Error> {
        let member = self.group.candidate(index)?;
        let client = member.client.clone();
        let provider = member.provider.clone();
        let cancel = self.cancel.clone();
        let physical = Discovery::target(member.model.clone(), self.requested.clone());
        let answer = match self.operation {
            Discovery::List => {
                let mut list = client.list_models(provider, cancel).await?;
                if !self.operation.advertised(list.is_empty()) {
                    return Ok(None);
                }
                for entry in &mut list {
                    self.rebase(entry);
                }
                Answer::List(list)
            }
            Discovery::Resolve => {
                let mut model = client.resolve_model(provider, physical, cancel).await?;
                self.rebase(&mut model);
                Answer::Resolved(model)
            }
            Discovery::Prepare => {
                let prepared = client.prepare_call(provider, physical, cancel).await?;
                let mut model = prepared.model.clone();
                self.rebase(&mut model);
                let group = Failover(self.group.clone());
                Answer::Ready(PreparedAdapterCall::new(model, move |request| {
                    group.begin(request, Some((index, prepared)))
                }))
            }
        };
        Ok(Some(answer))
    }

    async fn aborted(&self) -> Result<bool, Error> {
        Ok(self.cancel.reason().is_some())
    }
    async fn eligible(&self, error: &Error) -> Result<bool, Error> {
        Ok(model_code(error).is_some_and(|code| self.group.policy.eligible(code, error)))
    }
    async fn trip(&self, index: u32, tried: &[u32], error: &Error) -> Result<(), Error> {
        let now = self.group.now();
        let order = self.group.routes().order(now);
        let next = Discovery::next_member(order, |n| Ok::<_, Error>(tried.contains(&n)))?;
        self.group.switch(&self.provider, (index, next), error)
    }
}

impl Failover {
    pub(super) fn list(&self, provider: String, cancel: Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        let query = Lookup::new(self, Discovery::List, provider, cancel);
        Box::pin(async move {
            match query.run().await? {
                Some(Answer::List(list)) => Ok(list),
                _ => Ok(Vec::new()),
            }
        })
    }

    pub(super) fn resolve(&self, provider: String, id: String, cancel: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        let mut query = Lookup::new(self, Discovery::Resolve, provider, cancel);
        query.requested = id;
        Box::pin(async move {
            match query.run().await? {
                Some(Answer::Resolved(model)) => Ok(model),
                _ => Err(Error::host("missing failover route")),
            }
        })
    }

    /// Resolve a private adapter now and recheck cooldowns on dispatch.
    pub fn prepare_member(&self, provider: String, id: String, cancel: Cancel) -> ModelDiscovery<PreparedAdapterCall> {
        let mut query = Lookup::new(self, Discovery::Prepare, provider, cancel);
        query.requested = id;
        Box::pin(async move {
            match query.run().await? {
                Some(Answer::Ready(call)) => Ok(call),
                _ => Err(Error::host("missing failover route")),
            }
        })
    }
}
