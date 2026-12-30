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
