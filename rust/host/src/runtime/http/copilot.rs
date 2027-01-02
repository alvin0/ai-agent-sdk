//! A Copilot route owns one immutable connection per protocol and a shared grant.
use super::{
    Copilot, CopilotDecision, CopilotEndpoint, CopilotRouter, Error, HttpModel, Material, ModelInfo, ModelRequest,
    ProviderConfig, ResolvedModel, named_target,
};
use crate::{Model, ModelStream, core::provider_copilot, login::CopilotTokens};
use std::sync::{Arc, Mutex, MutexGuard};

type Observer = Box<dyn Fn(&CopilotDecision) + Send + Sync>;

/// Copilot with a shared API credential and a fixed wire protocol per model.
/// Responses and chat share one prompt cache key and one catalog.
pub struct CopilotModel {
    router: Mutex<CopilotRouter>,
    chat: HttpModel,
    responses: HttpModel,
    observer: Option<Observer>,
}

impl CopilotModel {
    /// Configure both endpoints without credential I/O. Validate their URLs
    /// immediately. Credentials are resolved once per logical model request.
    pub fn new(config: Copilot, credentials: Arc<CopilotTokens>) -> Result<Self, Error> {
        let key = match &config.prompt_cache_key {
            Some(key) => key.clone(),
            None => random_id()?,
        };
        let responses = side(config.side(CopilotEndpoint::Responses, &key), credentials.clone())?;
        let chat = side(config.side(CopilotEndpoint::ChatCompletions, &key), credentials)?;
        Ok(Self {
            router: Mutex::new(config.router()),
            chat,
            responses,
            observer: None,
        })
    }

    /// Observe the selected route before each stream starts. Off by default.
    pub fn on_endpoint(mut self, observer: impl Fn(&CopilotDecision) + Send + Sync + 'static) -> Self {
        self.observer = Some(Box::new(observer));
        self
    }

    /// List the models configured for this route.
    pub fn catalog(&self) -> &[ModelInfo] {
        self.chat.catalog()
    }

    /// Resolve display metadata and context and output budgets.
    pub fn resolve_model(&self, id: &str) -> Result<ResolvedModel, Error> {
        self.chat.resolve_model(id)
    }

    /// Set an endpoint from a catalog for an as-yet unused model.
    pub fn learn(&self, id: &str, endpoint: Option<CopilotEndpoint>) {
        self.router().learn(id, endpoint)
    }

    fn router(&self) -> MutexGuard<'_, CopilotRouter> {
        self.router.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

use crate::runtime::{ModelDiscovery, ResolvedModelInfo};
impl Model for CopilotModel {
    fn list_models(&self, provider: String, _cancel: crate::Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        let result = ResolvedModelInfo::catalog(&provider, self.catalog(), |id| self.resolve_model(id));
        Box::pin(async move { result })
    }

    fn resolve_model(&self, provider: String, id: String, _cancel: crate::Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        let result = self.resolve_model(&id).map(|entry| entry.on_route(provider));
        Box::pin(async move { result })
    }

    fn input_modalities(&self, model: &str) -> Option<&[crate::InputModality]> {
        match self.router().decide(model).endpoint {
            CopilotEndpoint::ChatCompletions => self.chat.input_modalities(model),
            CopilotEndpoint::Responses => self.responses.input_modalities(model),
        }
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let decision = self.router().decide(&request.model);
        if let Some(observer) = &self.observer {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| observer(&decision)));
        }
        match decision.endpoint {
            CopilotEndpoint::ChatCompletions => self.chat.stream(request),
            CopilotEndpoint::Responses => self.responses.stream(request),
        }
    }
}

fn side(config: ProviderConfig, credentials: Arc<CopilotTokens>) -> Result<HttpModel, Error> {
    let url = named_target(&config)?;
    let plan = Arc::new(config.prepare()?);
    HttpModel::connect(plan.protocol(), url, Some(plan), move || {
        let source = credentials.clone();
        async move {
            let api = source
                .acquire()
                .await
                .map_err(|error| Error::model(error.code, error.message))?;
            let headers = source.generation_headers(&api, random_id()?);
            Ok(Material::Headers(headers))
        }
    })
}

fn random_id() -> Result<String, Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::host("Cannot generate Copilot identifier"))?;
    Ok(provider_copilot::selection::request_id(bytes))
}
