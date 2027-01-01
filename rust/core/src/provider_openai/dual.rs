//! Select the OpenAI protocol for a model and combine both catalogs.
use crate::composition::registry::{
    ProviderInfo,
    catalog::{self, CatalogSnapshot, CatalogState, ModelInfo},
};
use std::{collections::HashMap, time::SystemTime};

/// API selected for a model. The default is Responses.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum OpenAiApi {
    /// Responses generation and event stream.
    #[default]
    Responses,
    /// Chat Completions generation and event stream.
    ChatCompletions,
}

impl OpenAiApi {
    /// Visit and publish both endpoints in this order, independent of the default.
    pub fn order() -> [Self; 2] {
        [Self::Responses, Self::ChatCompletions]
    }

    /// Resolve a route. The adapter default only applies to an unlisted model.
    pub fn resolve(self, configured: Option<Self>) -> Self {
        configured.unwrap_or(self)
    }

    /// Select the wire protocol. Unknown spellings use Responses.
    pub fn select(name: &str) -> Self {
        if name == "chat-completions" {
            Self::ChatCompletions
        } else {
            Self::Responses
        }
    }
    /// Name used in adapter configuration.
    pub fn name(self) -> &'static str {
        match self {
            Self::Responses => "responses",
            Self::ChatCompletions => "chat-completions",
        }
    }
}

/// The side or sides responsible for an adapter operation.
pub enum Dispatch {
    /// Provider identity and retry policy come from Responses.
    Provider,
    /// Observe both catalogs. False requests only the models.
    Both {
        /// Include observation metadata.
        snapshot: bool,
    },
    /// Resolve and prepare use a model id. Streaming takes the id from the request.
    Model {
        /// The input is a full request.
        stream: bool,
    },
}

/// Route a binding method before invoking either provider.
pub fn dispatch(method: &str) -> Dispatch {
    match method {
        "providerInfo" | "providerRetryPolicy" => Dispatch::Provider,
        "listModels" | "modelCatalog" => Dispatch::Both {
            snapshot: method == "modelCatalog",
        },
        _ => Dispatch::Model {
            stream: method == "stream",
        },
    }
}

/// Metadata computed for each combined snapshot, including empty catalogs.
pub struct Publication {
    /// Empty if neither side supplied models, fresh otherwise.
    pub state: CatalogState,
    /// Stable, Responses-first revision pair.
    pub revision: String,
}

impl Publication {
    /// Combine two revision identifiers without changing the order of the model lists.
    pub fn new(empty: bool, responses: &str, chat: &str) -> Self {
        Self {
            state: catalog::generation_state(empty),
            revision: format!("dual-api:{responses}+{chat}"),
        }
    }
}

/// Static catalogs from two HTTP adapters, in Responses then Chat order.
pub struct MixedCatalog {
    fallback: OpenAiApi,
    routes: HashMap<String, OpenAiApi>,
    rows: Vec<ModelInfo>,
}

impl MixedCatalog {
    /// Use the configured default for model ids not listed on either endpoint.
    pub fn new(responses: &[ModelInfo], chat: &[ModelInfo], fallback: OpenAiApi) -> Self {
        let mut routes = HashMap::new();
        let mut rows = Vec::with_capacity(responses.len() + chat.len());
        for api in OpenAiApi::order() {
            let side = match api {
                OpenAiApi::Responses => responses,
                OpenAiApi::ChatCompletions => chat,
            };
            for model in side {
                routes.insert(model.id.clone(), api);
                rows.push(model.clone());
            }
        }
        Self { fallback, routes, rows }
    }

    /// Models in combined, stable order.
    pub fn models(&self) -> &[ModelInfo] {
        &self.rows
    }

    /// Resolve an id using the same map for metadata and dispatch.
    pub fn endpoint(&self, id: &str) -> OpenAiApi {
        self.fallback.resolve(self.routes.get(id).copied())
    }

    /// Publish a combined observation at the supplied host time.
    pub fn snapshot(&self, provider: ProviderInfo, observed_at: SystemTime) -> CatalogSnapshot {
        let publication = Publication::new(self.rows.is_empty(), STATIC_REVISION, STATIC_REVISION);
        CatalogSnapshot {
            provider,
            observed_at,
            state: publication.state,
            revision: publication.revision,
            models: self.rows.clone(),
        }
    }
}

/// Revision used for a statically configured HTTP provider.
pub const STATIC_REVISION: &str = "http-static";
