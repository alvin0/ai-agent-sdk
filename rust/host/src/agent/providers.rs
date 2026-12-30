//! Keep model handles for subsequent invocation overrides. A session registration shadows the runtime.
use super::work::Work;
use crate::{Error, Model, Runtime};
use std::sync::Arc;

type Client = Arc<dyn Model>;

#[derive(Default)]
pub(super) struct Providers {
    pub(super) runtime: Option<Runtime>,
    local: Vec<(String, Client)>,
}

impl Providers {
    pub(super) fn register(&mut self, name: String, client: Client) {
        if let Some(entry) = self.local.iter_mut().find(|(route, _)| route == &name) {
            entry.1 = client;
        } else {
            self.local.push((name, client));
        }
    }

    pub(super) fn resolve(&self, name: &str) -> Option<Client> {
        self.local
            .iter()
            .find(|(route, _)| route == name)
            .map(|(_, client)| client.clone())
            .or_else(|| self.runtime.as_ref()?.resolve_model(name))
    }

    fn routes(&self) -> Vec<&str> {
        let mut routes = self.runtime.as_ref().map(Runtime::model_routes).unwrap_or_default();
        for (route, _) in &self.local {
            if !routes.contains(&route.as_str()) {
                routes.push(route);
            }
        }
        routes
    }
}

impl Work {
    pub(super) fn select(&mut self, host: &super::Resources, provider: String, model: String) -> Result<(), Error> {
        let template = self
            .template
            .as_ref()
            .unwrap_or(&host.requests)
            .with_model(provider, model)?;
        let route = template.provider();
        self.selected = Some(
            host.providers
                .resolve(route)
                .ok_or_else(|| Error::unavailable_model(route, host.providers.routes()))?,
        );
        self.template = Some(template);
        Ok(())
    }
}
