//! GitHub grant exchange and cache metadata for a Copilot account.
use super::{config, exchange, http, positive_integer};
use crate::{
    composition::{
        credentials::exchange_due,
        login::{GitHubGrant, LoginError},
    },
    io::{AbortController, Host, HttpRequest},
};
use serde::Serialize;
use serde_json::{Value, json};

/// The default token exchange origin.
pub const ROOT: &str = "https://api.github.com";
/// Exchange a GitHub OAuth grant for an ephemeral Copilot API token.
pub const PATH: &str = "/copilot_internal/v2/token";
/// HTTP method used by token exchanges.
pub const METHOD: &str = "GET";

/// Short-lived provider credential. Never persist or log this value.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotToken {
    /// Secret token presented to the API.
    pub token: String,
    /// Absolute expiry in Unix milliseconds.
    pub expires_at_ms: u64,
    /// Issuer-suggested early renewal, when provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_in_seconds: Option<u64>,
    /// Endpoint metadata. Does not authorize sending a credential to another origin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_api_endpoint: Option<String>,
}

impl CopilotToken {
    fn parse(raw: &Value) -> Result<Self, LoginError> {
        let value = raw.get("token").and_then(Value::as_str);
        let expiry = positive_integer(raw.get("expiresAtMs"));
        let (Some(token), Some(expires_at_ms)) = (value, expiry) else {
            return Err(LoginError::host("Invalid Copilot API token"));
        };
        Ok(Self {
            token: token.to_owned(),
            expires_at_ms,
            refresh_in_seconds: positive_integer(raw.get("refreshInSeconds")),
            declared_api_endpoint: raw
                .get("declaredApiEndpoint")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    /// Refresh at or beyond the earlier of the policy and server thresholds.
    pub fn due(&self, now: std::time::Duration, margin: std::time::Duration) -> bool {
        let expiry = std::time::Duration::from_millis(self.expires_at_ms);
        let refresh = self
            .refresh_in_seconds
            .map(|s| std::time::Duration::from_secs(s).as_secs_f64());
        exchange_due(
            expiry.as_secs_f64() * 1000.0,
            refresh,
            now.as_secs_f64() * 1000.0,
            margin.as_secs_f64() * 1000.0,
        )
    }
}

/// A validated GitHub exchange origin and editor identity.
#[derive(Clone)]
pub struct Exchange {
    base: String,
    hostname: String,
    /// Editor version. Defaults to the provider's VS Code identity.
    pub editor_version: String,
    /// Copilot extension version. Defaults to the provider's plugin identity.
    pub plugin_version: String,
}

impl Default for Exchange {
    fn default() -> Self {
        Self {
            base: ROOT.into(),
            hostname: "api.github.com".into(),
            editor_version: super::EDITOR.into(),
            plugin_version: super::PLUGIN.into(),
        }
    }
}

impl Exchange {
    /// Report a malformed issuer before credentials are resolved.
    pub fn invalid_url() -> LoginError {
        LoginError::setting(config::malformed_origin("githubApiBaseUrl").task_value())
    }

    /// Apply the same tenant refusal and URL admission as the token exchange binding.
    pub fn root(
        &mut self,
        href: &str,
        hostname: &str,
        (protocol, userinfo, local): (&str, bool, bool),
    ) -> Result<(), LoginError> {
        let tenant = exchange::tenant(hostname);
        if !tenant.is_null() {
            return Err(LoginError::from_fault(tenant));
        }
        let url = json!({"href":href,"protocol":format!("{protocol}:"),"credentials":userinfo});
        let input = json!({"url":url,"allowInsecureIssuer":local,"field":"githubApiBaseUrl"});
        let pin =
            config::origin("copilot:issuer", &input).map_err(|error| LoginError::from_fault(error.task_value()))?;
        self.base = super::text(pin.get("href")).to_owned();
        self.hostname = hostname.to_owned();
        Ok(())
    }

    /// Validate the store before cache admission.
    pub fn check(grant: Option<&GitHubGrant>, label: &str) -> Result<(), LoginError> {
        let input = json!({"token":grant.map(|value|&value.token),"label":label});
        config::credential(&input).map_err(|error| LoginError::from_fault(error.task_value()))?;
        Ok(())
    }

    /// Perform one bounded exchange, with redaction on failures.
    pub async fn run(&self, host: &impl Host, grant: &GitHubGrant) -> Result<CopilotToken, LoginError> {
        let headers = exchange_headers(
            format!("Bearer {}", grant.token),
            self.editor_version.clone(),
            self.plugin_version.clone(),
            "application/json".to_owned(),
        );
        let request = HttpRequest {
            method: METHOD.into(),
            url: format!("{}{PATH}", self.base),
            body: None,
            headers: headers
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        };
        let signal = AbortController::new().signal();
        let facts = json!({"operation":"token exchange","hostname":self.hostname,"secrets":[grant.token]});
        let token = http::execute(host, &signal, &facts, request)
            .await
            .map_err(LoginError::from_fault)?;
        CopilotToken::parse(&token)
    }
}

pub(crate) fn exchange_headers<T>(bearer: T, editor: T, plugin: T, accept: T) -> [(&'static str, T); 4] {
    [
        ("authorization", bearer),
        ("accept", accept),
        ("editor-version", editor),
        ("editor-plugin-version", plugin),
    ]
}
