//! Browser and device login for a revisioned Codex file. The application
//! opens the URL, receives the redirect, or presents a short user code.
use super::{CodexFile, CodexTokens, LoginError, LoginFile};
mod refresh;
pub use crate::core::provider_codex::login::{BrowserOptions, DeviceCode, DeviceProgress};
use crate::{
    TokioHost,
    core::provider_codex::login::{Authorization, Code, Login},
};
use reqwest::Url;
use std::{net::IpAddr, time::SystemTime};

/// A pending browser sign-in. Keep it in memory until the callback arrives.
pub struct BrowserLogin {
    authorization: Authorization,
    url: String,
}

impl BrowserLogin {
    /// Open this address in a browser. It contains a fresh challenge and state.
    pub fn url(&self) -> &str {
        &self.url
    }
    /// Value that must be returned unmodified in the callback.
    pub fn state(&self) -> &str {
        &self.authorization.state
    }
}

/// Codex authorization with explicit file storage, a 30 second timeout per
/// request and body, and a 1 MiB or 10,000 chunk response bound. Run login
/// futures on the current Tokio task. Dropping a future cancels pending I/O
/// except file commits already in progress.
pub struct CodexLogin {
    file: LoginFile<CodexFile>,
    login: Login,
}

impl CodexLogin {
    /// Use OpenAI's issuer and the public Codex CLI client id by default.
    pub fn new(file: LoginFile<CodexFile>) -> Self {
        Self {
            file,
            login: Login::official(),
        }
    }

    /// Override the issuer. Only HTTPS or a local loopback URL is accepted.
    pub fn issuer(mut self, url: &str) -> Result<Self, LoginError> {
        let url = parse(url)?;
        let loopback = url.host_str().is_some_and(|name| {
            name == "localhost"
                || name
                    .trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
        let credentials = !url.username().is_empty() || url.password().is_some();
        self.login.issuer(url.as_str(), (url.scheme(), credentials, loopback))?;
        Ok(self)
    }

    /// Set the public OAuth application id.
    pub fn client_id(mut self, id: impl Into<String>) -> Self {
        self.login.client_id(id.into());
        self
    }

    /// Create an authorization URL with a new PKCE verifier and state.
    /// The default redirect is http://localhost:1455/auth/callback.
    pub fn browser(&self, options: BrowserOptions) -> Result<BrowserLogin, LoginError> {
        let authorization = self.login.browser(&host()?, options)?;
        let mut url = parse(&self.login.authorize())?;
        url.query_pairs_mut().extend_pairs(&authorization.query);
        Ok(BrowserLogin {
            url: url.into(),
            authorization,
        })
    }

    /// Complete a browser sign-in using a redirect URL or the raw query.
    /// State and authorization errors are checked before accessing the file.
    pub async fn complete(&self, auth: &BrowserLogin, callback: &str) -> Result<CodexTokens, LoginError> {
        let callback = callback.trim();
        let url = if crate::core::provider_codex::login::has_scheme(callback) {
            parse(callback)?
        } else {
            let mut url = parse("http://localhost")?;
            url.set_query(Some(callback.strip_prefix('?').unwrap_or(callback)));
            url
        };
        let fields = ["state", "error", "code"].map(|name| {
            url.query_pairs()
                .find_map(|(key, value)| (key == name).then(|| value.into_owned()))
        });
        let grant = Login::callback(&auth.authorization, fields)?;
        let revision = self.file.read().await?.map(|version| version.revision);
        self.exchange(&host()?, grant, revision).await
    }

    /// Sign in with a device code. The callback receives the prompt and
    /// elapsed time before every poll. Approval times out after 15 minutes.
    pub async fn device(&self, progress: impl FnMut(DeviceProgress<'_>)) -> Result<CodexTokens, LoginError> {
        let revision = self.file.read().await?.map(|version| version.revision);
        let host = host()?;
        let grant = self.login.device(&host, progress).await?;
        self.exchange(&host, grant, revision).await
    }

    async fn exchange(
        &self,
        host: &TokioHost,
        code: Code,
        expected: Option<String>,
    ) -> Result<CodexTokens, LoginError> {
        let form = self.login.exchange_form(code)?;
        let mut url = parse("http://localhost")?;
        url.query_pairs_mut().extend_pairs(form);
        let tokens = self
            .login
            .exchange(host, url.query().unwrap_or_default().to_owned())
            .await?;
        let file = Login::document(host, tokens, &now()?)?;
        self.file.commit(&file, expected.as_deref()).await?;
        file.tokens
            .value()
            .cloned()
            .ok_or_else(|| LoginError::host("No tokens in login"))
    }
}

fn host() -> Result<TokioHost, LoginError> {
    TokioHost::new().map_err(|_| LoginError::host("Cannot initialize Codex client"))
}

fn parse(url: &str) -> Result<Url, LoginError> {
    Url::parse(url).map_err(|_| LoginError::host("Invalid OAuth URL"))
}

fn now() -> Result<String, LoginError> {
    let elapsed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| LoginError::host("Invalid system time"))?;
    let time = elapsed.as_secs();
    let date = crate::node::journal_runtime::date(time / 86_400);
    Ok(format!(
        "{date}T{:02}:{:02}:{:02}.{:03}Z",
        time / 3600 % 24,
        time / 60 % 60,
        time % 60,
        elapsed.subsec_millis()
    ))
}
