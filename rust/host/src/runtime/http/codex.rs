//! Codex connects the Responses protocol to the login's current account.
use super::{Codex, Dialect, HttpModel, Material, ProviderConfig, named_target};
use crate::{
    Error,
    core::provider_codex,
    login::{CodexLogin, LoginError},
};
use std::sync::Arc;

impl HttpModel {
    /// Use a shared Codex login. Reads the credential once per logical call,
    /// rotating before expiry. A provider refusal is returned without replay.
    /// Defaults to the ChatGPT Codex endpoint and a 272,000 token context.
    pub fn codex(config: ProviderConfig, login: Arc<CodexLogin>) -> Result<Self, Error> {
        let Dialect::Codex(options) = &config.dialect else {
            return Err(Error::config("A Codex provider requires the Codex dialect"));
        };
        let options = Arc::new(options.clone());
        let endpoint = named_target(&config)?;
        let plan = Arc::new(config.prepare()?);
        Self::connect(plan.protocol(), endpoint, Some(plan), move || {
            let login = login.clone();
            let options = options.clone();
            async move { resolve(&login, &options).await }
        })
    }
}

fn failure(error: LoginError) -> Error {
    Error::model(error.code, error.message)
}

async fn resolve(login: &CodexLogin, options: &Codex) -> Result<Material, Error> {
    let tokens = login.tokens().await.map_err(failure)?;
    let headers = provider_codex::generation_headers(&tokens, options.originator.as_deref(), &options.prompt_cache_key)
        .map_err(failure)?;
    for (_, value) in &headers {
        reqwest::header::HeaderValue::from_str(value)
            .map_err(|_| Error::model("INVALID_CREDENTIAL", "Invalid Codex credential header"))?;
    }
    Ok(Material::Headers(headers))
}
