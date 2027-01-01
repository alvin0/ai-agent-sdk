//! Freeze the public request layers, then select the model and per-call overrides.
use super::{CatalogModel, PreparedProvider};
use crate::{provider_http::policy, run_engine::agent::ProviderOptions};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

use policy::request::Overrides;
type Fields = Map<String, Value>;

/// Body layers are applied separately. Merging overlays ahead of time would
/// turn an instruction to remove a field into an absent field.
#[derive(Clone, Copy)]
pub(in crate::provider_http) struct Layers<'a>(Overrides<Option<&'a Fields>>);

impl<'a> Layers<'a> {
    pub(in crate::provider_http) fn agent(options: Option<&'a ProviderOptions>) -> Self {
        Self(Overrides {
            route: None,
            model: None,
            agent: options.map(|opts| &opts.body),
        })
    }

    fn overrides(&self) -> impl Iterator<Item = &'a Fields> {
        self.0.ordered().into_iter().flatten().filter(|layer| !layer.is_empty())
    }

    #[cfg(any(feature = "wire-anthropic-messages", feature = "wire-gemini-interactions"))]
    pub(in crate::provider_http) fn empty(&self) -> bool {
        self.overrides().next().is_none()
    }

    #[cfg(any(feature = "wire-anthropic-messages", feature = "wire-gemini-interactions"))]
    pub(in crate::provider_http) fn replaces(&self, field: &str) -> bool {
        self.overrides().any(|fields| fields.contains_key(field))
    }

    pub(in crate::provider_http) fn apply(self, mut body: Value) -> Value {
        for layer in self.overrides() {
            policy::objects::overlay(&mut body, layer);
        }
        body
    }
}

pub(in crate::provider_http) struct Selection<'a> {
    pub(in crate::provider_http) layers: Layers<'a>,
    pub(in crate::provider_http) headers: Overrides<Option<&'a BTreeMap<String, String>>>,
}

impl PreparedProvider {
    pub(in crate::provider_http) fn select<'a>(
        &'a self,
        id: &str,
        options: Option<&'a ProviderOptions>,
    ) -> Selection<'a> {
        let row: Option<&CatalogModel> = CatalogModel::configured(&self.config.models, id);
        Selection {
            layers: Layers(Overrides {
                route: Some(&self.config.body),
                model: row.map(|model| &model.body),
                ..Layers::agent(options).0
            }),
            headers: Overrides {
                // The route's validated headers are already frozen at provider construction.
                route: None,
                model: row.map(|model| &model.headers),
                agent: options.map(|opts| &opts.headers),
            },
        }
    }

    pub(in crate::provider_http) fn append_query(&self, url: String) -> String {
        policy::query::configured(url, &self.config.query)
    }
}
