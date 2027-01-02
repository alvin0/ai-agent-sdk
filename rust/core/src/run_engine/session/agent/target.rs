use super::{Error, RequestTemplate};
use crate::run_engine::session::commands::Route;

impl RequestTemplate {
    /// Override the route and wire model for one invocation. The agent supplies both by default.
    pub fn with_model(&self, provider: impl Into<String>, model: impl Into<String>) -> Result<Self, Error> {
        let provider = provider.into();
        let model = model.into();
        Self::check_target(&provider, &model)?;
        let base = (&*self.definition.provider, &*self.definition.model);
        let selected = (Some(&*provider), Some(&*model));
        let same = crate::run_engine::call_config::same_model(base, selected);
        let mut request = self.clone();
        request.target = (!same).then_some(Route { provider, model });
        Ok(request)
    }

    /// Effective provider route, including any invocation override.
    pub fn provider(&self) -> &str {
        self.target
            .as_ref()
            .map_or(&self.definition.provider, |route| &route.provider)
    }

    /// Effective wire model, including any invocation override.
    pub fn model(&self) -> &str {
        self.target
            .as_ref()
            .map_or(&self.definition.model, |route| &route.model)
    }
}

/// Inputs supplied by the owner of an external journal for one checkpoint.
/// Unset fields inherit the original session configuration.
#[derive(Clone, Default)]
pub struct CompactionOptions {
    route: Option<Route>,
    reserve: Option<u32>,
    system: Option<String>,
    tools: Option<std::sync::Arc<[super::ToolSchema]>>,
}

impl CompactionOptions {
    /// Select the main request's route. A configured summary model still takes precedence.
    pub fn model(mut self, provider: impl Into<String>, model: impl Into<String>) -> Self {
        self.route = Some(Route {
            provider: provider.into(),
            model: model.into(),
        });
        self
    }

    /// Reserve tokens for the main answer. The summary has its own separate output limit.
    pub fn max_tokens(mut self, tokens: u32) -> Self {
        self.reserve = Some(tokens);
        self
    }

    /// Replace the entire system prompt. An empty string clears the inherited prompt.
    pub fn system(mut self, prompt: impl Into<String>) -> Self {
        self.system = Some(prompt.into());
        self
    }

    /// Supply the current schemas for cost estimation and replay. An empty list clears them.
    pub fn tools(mut self, tools: impl IntoIterator<Item = super::ToolSchema>) -> Self {
        self.tools = Some(tools.into_iter().collect());
        self
    }
}

impl RequestTemplate {
    /// Resolve standalone inputs without changing the template used by later calls.
    pub fn for_compaction(&self, options: CompactionOptions) -> Result<Self, Error> {
        let mut current = match options.route {
            Some(route) => self.with_model(route.provider, route.model)?,
            None => self.clone(),
        };
        if let Some(reserve) = options.reserve {
            current = current.with_max_tokens(reserve)?;
        }
        if let Some(prompt) = options.system {
            std::sync::Arc::make_mut(&mut current.definition).instructions = prompt;
        }
        if let Some(tools) = options.tools {
            current.definition.schema_names(&tools)?;
            current.tools = tools;
        }
        Ok(current)
    }

    /// Resolve the summary route for this template. By default the main provider serves it.
    pub fn summary_route(&self) -> &str {
        self.definition
            .compaction
            .as_ref()
            .and_then(|policy| policy.summarization_provider.as_deref())
            .unwrap_or_else(|| self.provider())
    }
}
