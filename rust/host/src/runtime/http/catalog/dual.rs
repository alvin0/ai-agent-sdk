//! A named OpenAI provider with two independently configured HTTP protocols.
pub use crate::core::provider_openai::dual::OpenAiApi;
use crate::{
    Error, Model, ModelRequest, ModelStream,
    core::provider_openai::dual::MixedCatalog,
    runtime::{
        CatalogSnapshot, ModelInfo, ProviderInfo,
        http::{HttpModel, ResolvedModel},
    },
};

/// Combine a Responses model and a Chat Completions model.
/// Configure each named HTTP adapter with the models on that side. Models
/// absent from both catalogs use the selected default, normally Responses.
pub struct OpenAiDualApiAdapter {
    responses: HttpModel,
    chat: HttpModel,
    catalog: MixedCatalog,
}

impl OpenAiDualApiAdapter {
    /// Capture both static catalogs. No credentials are read until a stream starts.
    pub fn new(responses: HttpModel, chat: HttpModel, default_api: OpenAiApi) -> Self {
        let catalog = MixedCatalog::new(responses.catalog(), chat.catalog(), default_api);
        Self {
            responses,
            chat,
            catalog,
        }
    }

    fn adapter(&self, model: &str) -> &HttpModel {
        match self.catalog.endpoint(model) {
            OpenAiApi::Responses => &self.responses,
            OpenAiApi::ChatCompletions => &self.chat,
        }
    }

    /// Return both lists, Responses first.
    pub fn catalog(&self) -> &[ModelInfo] {
        self.catalog.models()
    }

    /// Observe the combined catalog at the current time.
    pub fn model_catalog(&self, provider: impl Into<ProviderInfo>) -> CatalogSnapshot {
        self.catalog.snapshot(provider.into(), std::time::SystemTime::now())
    }

    /// Use the selected side's budget and metadata, including its fallback for unknown ids.
    pub fn resolve_model(&self, id: &str) -> Result<ResolvedModel, Error> {
        self.adapter(id).resolve_model(id)
    }
}

use crate::runtime::{ModelDiscovery, ResolvedModelInfo};
impl Model for OpenAiDualApiAdapter {
    fn list_models(&self, provider: String, _cancel: crate::Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        let result = ResolvedModelInfo::catalog(&provider, self.catalog(), |id| self.resolve_model(id));
        Box::pin(async move { result })
    }

    fn resolve_model(&self, provider: String, id: String, _cancel: crate::Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        let result = self.resolve_model(&id).map(|entry| entry.on_route(provider));
        Box::pin(async move { result })
    }

    fn input_modalities(&self, id: &str) -> Option<&[crate::core::run_engine::agent::InputModality]> {
        self.adapter(id).input_modalities(id)
    }
    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.adapter(&request.model).stream(request)
    }
}
