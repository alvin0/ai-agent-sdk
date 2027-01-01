//! Acquire GitHub Copilot API tokens from an interoperable file.
use super::{CopilotFile, GitHubGrant, LoginError, LoginFile};
use super::{CredentialStore, storage::Store};
use crate::core::provider_copilot::acquisition::{Acquisition, acquire};
pub use crate::core::provider_copilot::tokens::CopilotToken;
use crate::{
    core::provider_copilot::tokens::Exchange,
    runtime::slot::{Key, Shared, Stopped},
};
use reqwest::Url;
use std::{
    net::IpAddr,
    sync::Arc,
    time::{Duration, SystemTime},
};

#[derive(Clone)]
struct Grant {
    github: GitHubGrant,
    revision: String,
    margin: Duration,
}

impl From<Stopped> for LoginError {
    fn from(error: Stopped) -> Self {
        Self::host(match error {
            Stopped::Runtime => "Copilot exchange requires a Tokio runtime",
            Stopped::Producer => "Copilot exchange stopped",
        })
    }
}

impl Key for Grant {
    type Token = CopilotToken;
    type Error = LoginError;
    fn reusable(&self, held: &Self, token: &CopilotToken) -> bool {
        self.revision == held.revision
            && self.same_grant(held)
            && SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .is_ok_and(|now| !token.due(now, self.margin))
    }
    fn same_grant(&self, active: &Self) -> bool {
        self.github.token == active.github.token
    }
}

/// Share this source across models. Only the GitHub grant is read from disk.
/// The short-lived API token stays in memory and never selects a new origin.
pub struct CopilotTokens {
    file: Arc<Store<CopilotFile>>,
    exchange: Exchange,
    margin: Duration,
    slot: Arc<Shared<Grant>>,
}

impl CopilotTokens {
    #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
    pub(crate) fn generation_headers(&self, api: &CopilotToken, id: String) -> Vec<(String, String)> {
        crate::core::provider_copilot::selection::generation_headers(
            format!("Bearer {}", api.token),
            self.exchange.editor_version.clone(),
            self.exchange.plugin_version.clone(),
            id,
        )
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
    }

    /// Exchange at api.github.com with a five minute early refresh margin.
    pub fn new(file: LoginFile<CopilotFile>) -> Self {
        Self::bind(Store::File(file))
    }

    /// Use an application-managed store with the same defaults and revision checks as a file.
    pub fn with_store(store: impl CredentialStore<CopilotFile>) -> Self {
        Self::bind(Store::custom(store))
    }

    fn bind(file: Store<CopilotFile>) -> Self {
        Self {
            file: Arc::new(file),
            exchange: Exchange::default(),
            margin: Duration::from_secs(300),
            slot: Shared::new(),
        }
    }

    /// Override the GitHub API root. Only loopback may use HTTP.
    pub fn api_root(mut self, base: &str) -> Result<Self, LoginError> {
        let url = Url::parse(base).map_err(|_| Exchange::invalid_url())?;
        let name = url.host_str().unwrap_or_default();
        let local = name == "localhost"
            || name
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        let credentials = !url.username().is_empty() || url.password().is_some();
        self.exchange
            .root(url.as_str(), name, (url.scheme(), credentials, local))?;
        self.slot = Shared::new();
        Ok(self)
    }

    /// Override the editor and plugin version headers for an exchange.
    pub fn editor(mut self, editor: String, plugin: String) -> Self {
        self.exchange.editor_version = editor;
        self.exchange.plugin_version = plugin;
        self.slot = Shared::new();
        self
    }

    /// Refresh this far before expiry or earlier when the issuer requests it.
    pub fn margin(mut self, margin: Duration) -> Self {
        self.margin = margin;
        self
    }

    /// Acquire the shared token for the current credential revision.
    pub async fn acquire(&self) -> Result<CopilotToken, LoginError> {
        self.get(false).await
    }

    /// Ignore the held token, joining a pending exchange for this grant if present.
    pub async fn force_refresh(&self) -> Result<CopilotToken, LoginError> {
        self.get(true).await
    }

    /// Forget the reusable service token. The credential file is unchanged.
    pub fn invalidate(&self) {
        self.slot.invalidate()
    }

    async fn get(&self, force: bool) -> Result<CopilotToken, LoginError> {
        acquire(Request { service: self, force }).await
    }
}

struct Request<'a> {
    service: &'a CopilotTokens,
    force: bool,
}

impl<'a> Acquisition for Request<'a> {
    type Record = Option<super::LoginRecord<CopilotFile>>;
    type Error = LoginError;
    type Grant = Grant;
    type Cache = &'a Arc<Shared<Grant>>;
    type Output = CopilotToken;

    async fn read(&mut self) -> Result<Self::Record, LoginError> {
        self.service.file.read().await
    }

    fn validate(&self, record: Self::Record) -> Result<Grant, LoginError> {
        let grant = record.as_ref().map(|entry| &entry.value.github);
        Exchange::check(grant, &self.service.file.label())?;
        let record = record.ok_or_else(|| LoginError::host("Missing GitHub grant"))?;
        Ok(Grant {
            github: record.value.github,
            revision: record.revision,
            margin: self.service.margin,
        })
    }

    fn cache(&self) -> Result<Self::Cache, LoginError> {
        Ok(&self.service.slot)
    }
    fn forced(&self) -> Result<bool, LoginError> {
        Ok(self.force)
    }
    fn invalidate(&self, cache: &Self::Cache) -> Result<(), LoginError> {
        cache.invalidate();
        Ok(())
    }

    async fn acquire(self, cache: Self::Cache, key: Grant) -> Result<CopilotToken, LoginError> {
        let file = self.service.file.clone();
        let exchange = self.service.exchange.clone();
        let github = key.github.clone();
        cache
            .acquire(key, async move {
                file.operation()
                    .perform(move |_, host, runtime| runtime.block_on(exchange.run(host, &github)))
                    .await
            })
            .await
    }
}
