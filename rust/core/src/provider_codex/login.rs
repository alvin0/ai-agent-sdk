//! Codex OAuth plans, shared by the native application and browser bindings.
use super::{http, oauth};
use crate::{
    composition::login::{CodexFile, CodexTokens, LoginError},
    io::{AbortController, Host, HttpRequest},
    provider_http::policy::Fault,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

mod defaults;
pub use defaults::*;

/// Sign-in mode for an OAuth grant.
pub const MODE: &str = "chatgpt";
/// Browser authorization endpoint.
pub const AUTHORIZE: &str = "/oauth/authorize";
/// Per-leg deadline for acquiring or consuming an OAuth response.
pub const TIMEOUT_MS: u32 = 30_000;
/// Maximum bytes accepted from an OAuth endpoint.
pub const MAX_BYTES: u32 = 1_048_576;
/// Maximum body reads accepted from an OAuth endpoint.
pub const MAX_CHUNKS: u32 = 10_000;

/// A step of the sign-in protocol.
#[derive(Clone, Copy)]
pub enum Grant {
    /// Begin device authorization.
    Device,
    /// Poll for approval.
    Poll,
    /// Exchange the browser or device authorization code.
    Exchange,
    /// Renew an existing grant.
    Refresh,
}

impl Grant {
    /// Path beneath the configured issuer.
    pub const fn path(self) -> &'static str {
        match self {
            Self::Device => "/api/accounts/deviceauth/usercode",
            Self::Poll => "/api/accounts/deviceauth/token",
            Self::Exchange | Self::Refresh => "/oauth/token",
        }
    }

    /// All four OAuth exchanges use POST.
    pub const fn method(self) -> &'static str {
        "POST"
    }

    /// Encoding required for this step.
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Exchange => "application/x-www-form-urlencoded",
            _ => "application/json",
        }
    }

    fn endpoint(self) -> &'static str {
        match self {
            Self::Device => "the device-code endpoint",
            Self::Poll => "the device-token endpoint",
            Self::Exchange | Self::Refresh => "the token endpoint",
        }
    }
}

/// Decide on pending responses before the next clock read.
pub(super) fn pending(status: u64) -> bool {
    matches!(status, 403 | 404)
}

pub(super) fn poll_delay(interval: f64, elapsed: f64) -> Result<u64, Value> {
    let remaining = f64::from(oauth::DEVICE_WAIT_MS) - elapsed;
    if remaining <= 0.0 {
        return Err(oauth::sdk_error(
            "CODEX_AUTH_TIMEOUT",
            "device-code login timed out after 15 minutes without approval",
        ));
    }
    let delay = (interval * 1_000.0).min(remaining).max(0.0);
    Ok(delay.floor().to_string().parse().unwrap_or_default())
}

/// Browser login overrides. No workspace restriction by default.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserOptions {
    /// Defaults to http://localhost:1455/auth/callback.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirect_uri: Option<String>,
    /// Limit organization selection to this workspace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
}

/// Authorization information to retain until the callback.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Authorization {
    /// Ordered fields to send to the authorization endpoint.
    pub query: Vec<(String, String)>,
    /// Anti-forgery value checked on completion.
    pub state: String,
    redirect_uri: String,
    code_verifier: String,
}

/// Device prompt received from the issuer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    /// Page to open for verification.
    pub verification_url: String,
    /// Short code to show the user.
    pub user_code: String,
    /// Pending authorization identifier.
    pub device_auth_id: String,
    interval_seconds: f64,
}

impl DeviceCode {
    /// Issuer-specified wait. Defaults to five seconds.
    pub fn interval(&self) -> Duration {
        Duration::try_from_secs_f64(self.interval_seconds).unwrap_or(Duration::MAX)
    }
}

/// User-facing progress before the first and subsequent grant attempts.
pub enum DeviceProgress<'a> {
    /// Show this verification link and code once.
    Prompt(&'a DeviceCode),
    /// Time since polling started.
    Poll(Duration),
}

/// One-use grant. The verifier is retained only through the token exchange.
pub struct Code {
    code: String,
    verifier: String,
    redirect: Option<String>,
}

/// Approved issuer and public OAuth application.
#[derive(Clone)]
pub struct Login {
    issuer: String,
    client_id: String,
}

pub(super) fn fault(error: Fault) -> LoginError {
    LoginError::from_fault(error.task_value())
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, LoginError> {
    serde_json::from_value(value).map_err(|_| LoginError::host("Invalid Codex OAuth reply"))
}

impl Login {
    /// Use the public Codex CLI application at OpenAI's issuer.
    pub fn official() -> Self {
        Self {
            issuer: ISSUER.into(),
            client_id: CLIENT_ID.into(),
        }
    }

    /// Validate the host's parsed URL facts before disclosing login data.
    pub fn issuer(&mut self, raw: &str, (scheme, credentials, loopback): (&str, bool, bool)) -> Result<(), LoginError> {
        self.issuer = decode(
            super::oauth_issuer(&json!([credentials, format!("{scheme}:"), loopback, raw]))
                .map_err(|error| LoginError::setting(error.task_value()))?,
        )?;
        Ok(())
    }

    /// Override the public OAuth application id.
    pub fn client_id(&mut self, id: String) {
        self.client_id = id
    }

    /// Unencoded authorization endpoint URL.
    pub fn authorize(&self) -> String {
        format!("{}{AUTHORIZE}", self.issuer)
    }

    /// Draw a fresh verifier and anti-forgery state.
    pub fn browser(&self, host: &impl Host, options: BrowserOptions) -> Result<Authorization, LoginError> {
        let mut input = json!(options);
        crate::provider_http::put(&mut input, "clientId", json!(self.client_id));
        decode(oauth::browser_authorization(host, &input).map_err(LoginError::from_fault)?)
    }

    /// Check state before consulting the store or performing an exchange.
    pub fn callback(auth: &Authorization, params: [Option<String>; 3]) -> Result<Code, LoginError> {
        let [state, error, code] = params;
        let code = oauth::browser_callback(&json!([state, auth.state, error, code])).map_err(fault)?;
        Ok(Code {
            code: decode(code)?,
            verifier: auth.code_verifier.clone(),
            redirect: Some(auth.redirect_uri.clone()),
        })
    }

    /// Ask the configured issuer for a device prompt.
    pub async fn request_prompt(&self, host: &impl Host) -> Result<DeviceCode, LoginError> {
        let request = json!({"client_id":self.client_id});
        let (status, body) = self.send(host, Grant::Device, request.to_string()).await?;
        let value = oauth::device_code(&json!([self.issuer, parse(Grant::Device, status, body)?])).map_err(fault)?;
        decode(value)
    }
    /// Poll a previously displayed prompt for up to fifteen minutes.
    pub async fn wait_for_approval(
        &self,
        host: &impl Host,
        prompt: DeviceCode,
        mut notify: impl FnMut(DeviceProgress<'_>),
    ) -> Result<Code, LoginError> {
        let start = host.now_ms();
        loop {
            let elapsed = Duration::try_from_secs_f64((host.now_ms() - start) / 1000.0).unwrap_or_default();
            notify(DeviceProgress::Poll(elapsed));
            let body = json!({"device_auth_id":prompt.device_auth_id,"user_code":prompt.user_code});
            let (status, body) = self.send(host, Grant::Poll, body.to_string()).await?;
            if !pending(u64::from(status)) {
                let value = parse(Grant::Poll, status, body)?;
                return Ok(Code {
                    code: required(Grant::Poll, &value, "authorization_code")?,
                    verifier: required(Grant::Poll, &value, "code_verifier")?,
                    redirect: None,
                });
            }
            let wait = poll_delay(prompt.interval_seconds, host.now_ms() - start).map_err(LoginError::from_fault)?;
            host.sleep(wait, &AbortController::new().signal())
                .await
                .map_err(|_| LoginError::host("Poll timer stopped"))?;
        }
    }

    /// Ordered fields to encode as application/x-www-form-urlencoded.
    pub fn exchange_form(&self, code: Code) -> Result<Vec<(String, String)>, LoginError> {
        decode(oauth::exchange_form(&json!([
            self.issuer,
            code.code,
            code.verifier,
            code.redirect,
            self.client_id
        ])))
    }

    /// Exchange the encoded grant for a renewable token set.
    pub async fn exchange(&self, host: &impl Host, form: String) -> Result<CodexTokens, LoginError> {
        let (status, text) = self.send(host, Grant::Exchange, form).await?;
        let value = parse(Grant::Exchange, status, text)?;
        let read = |name| required(Grant::Exchange, &value, name);
        decode(
            json!({"id_token":read("id_token")?,"access_token":read("access_token")?,
            "refresh_token":read("refresh_token")?}),
        )
    }

    /// Persistable file with an independent login id and account inferred from the ID token.
    pub fn document(host: &impl Host, tokens: CodexTokens, now: &str) -> Result<CodexFile, LoginError> {
        let id = crate::provider_antigravity::uuid(host).map_err(|_| LoginError::host("No login entropy available"))?;
        decode(oauth::document(json!(tokens), json!(id), &json!(now)))
    }
}

impl Login {
    pub(super) fn refresh_body(&self, token: &str) -> String {
        super::refresh::body(Some(&json!(self.client_id)), Some(&json!(token)))
    }

    pub(super) async fn send(&self, host: &impl Host, grant: Grant, body: String) -> Result<(u16, String), LoginError> {
        let request = HttpRequest {
            url: format!("{}{}", self.issuer, grant.path()),
            method: grant.method().into(),
            headers: vec![("content-type".into(), grant.content_type().into())],
            body: Some(body.into_bytes()),
        };
        let controller = AbortController::new();
        let signal = controller.signal();
        let timeout = || LoginError::host("The operation was aborted due to timeout");
        let expire = || controller.timeout_after(host, u64::from(TIMEOUT_MS), Value::Null);
        let response = crate::provider_http::race(host.fetch(request, &signal), expire())
            .await
            .map_err(|_| timeout())?
            .map_err(|_| LoginError::host("Codex OAuth request failed"))?;
        let status = response.status;
        if super::redirect(&json!({"status":status})) {
            return Err(LoginError::host("Codex OAuth rejected a redirect before following it"));
        }
        match grant {
            Grant::Device => {
                oauth::status(&json!([status, self.issuer]), "device-code request").map_err(fault)?;
            }
            Grant::Exchange => {
                oauth::status(&json!([status]), "token exchange").map_err(fault)?;
            }
            Grant::Poll if pending(u64::from(status)) => return Ok((status, String::new())),
            Grant::Poll => oauth::poll_status(u64::from(status)).map_err(LoginError::from_fault)?,
            Grant::Refresh => {}
        };
        let text = crate::provider_http::race(http::oauth_text(response, &signal), expire())
            .await
            .map_err(|_| timeout())?
            .map_err(LoginError::from_fault)?;
        Ok((status, text))
    }
}

pub(super) fn parse(grant: Grant, status: u16, body: String) -> Result<Value, LoginError> {
    super::oauth_json(&json!([body, grant.endpoint(), status])).map_err(fault)
}

fn required(grant: Grant, value: &Value, key: &str) -> Result<String, LoginError> {
    decode(super::oauth_string(&json!([value.get(key), key, grant.endpoint()])).map_err(fault)?)
}
/// Whether this callback is a full redirect URL instead of a query.
pub fn has_scheme(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once("://") else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}
