//! Typed browser authorization and revision-aware credential resolution.
use super::{
    auth, oauth,
    store::{self, Storage},
    text,
};
use crate::{
    composition::login::{AntigravityFile, LoginError, transactions::LoginPlan},
    io::{AbortController, Host},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::AtomicBool};

/// Browser and refresh options. The application supplies its OAuth client.
/// Credentials and authorization secrets are intentionally excluded from Debug.
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AntigravityOptions {
    /// OAuth client id. Required at sign-in. Refresh defaults to the stored client.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Optional client secret. Never written to the login file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// Browser endpoint. Defaults to Google OAuth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorization_url: Option<String>,
    /// Grant endpoint. Defaults to Google OAuth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_url: Option<String>,
    /// Account endpoint. Defaults to Google UserInfo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_info_url: Option<String>,
    /// Project discovery endpoint. Defaults to the Cloud Code service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Override the SDK user agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Optional existing Cloud Code project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Per-request deadline in milliseconds. Defaults to 30 seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_timeout_ms: Option<u32>,
    /// Response limit. Defaults to one MiB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_response_bytes: Option<u64>,
    /// Permit cleartext HTTP endpoints, disabled by default.
    pub allow_insecure_http: bool,
}

/// Pending Google sign-in. Clones share one consumption flag.
#[derive(Clone)]
pub struct AntigravityAuthorization {
    data: Value,
    consumed: Arc<AtomicBool>,
}

/// Google account associated with a discovered project.
#[derive(Serialize, Deserialize)]
pub struct Account {
    /// Email from the user info endpoint.
    pub email: String,
}

/// Summary returned after committing an Antigravity login.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntigravityIdentity {
    /// Project selected during Cloud Code discovery.
    pub project_id: String,
    /// Optional account metadata. Transient user info errors may omit it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
}

impl AntigravityAuthorization {
    /// Authorization URL with a fresh state and PKCE challenge.
    pub fn url(&self) -> &str {
        text(&self.data, "url")
    }

    /// Opaque anti-forgery state.
    pub fn state(&self) -> &str {
        text(&self.data, "state")
    }

    /// Start browser authorization with a loopback HTTP callback.
    pub fn start(host: &impl Host, options: &AntigravityOptions, redirect: &str) -> Result<Self, LoginError> {
        let mut input = json!(options);
        super::include(&mut input, "redirectUri", Some(&json!(redirect)));
        let data = oauth::authorize(host, &input).map_err(LoginError::setting)?;
        Ok(Self {
            data,
            consumed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Check the callback, redeem the grant and persist only after project discovery.
    pub async fn finish(
        &self,
        context: LoginContext<'_, impl Host>,
        callback: &str,
        date: fn() -> Result<String, LoginError>,
    ) -> Result<AntigravityIdentity, LoginError> {
        let query = callback.split_once('?').map_or(callback, |(_, raw)| raw);
        let query = query.split_once('#').map_or(query, |(raw, _)| raw);
        let params = |name: &str| {
            url::form_urlencoded::parse(query.as_bytes())
                .filter_map(|(key, value)| (key == name).then(|| value.into_owned()))
                .collect::<Vec<_>>()
        };
        let packet = json!({"authorization":self.data,"options":context.options,
            "states":params("state"),"codes":params("code"),"denied":!params("error").is_empty()});
        let store = Storage::Browser {
            plan: context.file,
            consumed: &self.consumed,
            date,
        };
        let result = oauth::complete(context.host, &AbortController::new().signal(), &packet, store)
            .await
            .map_err(LoginError::from_fault)?;
        serde_json::from_value(result).map_err(|_| LoginError::host("Invalid project response"))
    }
}

/// Credential resolution before entering the grant-specific queue.
pub enum Admission {
    /// A usable, unexpired login.
    Current(AntigravityFile),
    /// A grant within a minute of expiry.
    Renew(Renewal),
}

/// Revision to compare again under the refresh lock.
pub struct Renewal(Value);

impl Renewal {
    /// Stable refresh queue identity.
    pub fn identity(&self) -> &str {
        text(&self.0, "loginId")
    }

    /// Rotate if still needed or adopt a winning writer of the same login.
    pub async fn execute(mut self, context: LoginContext<'_, impl Host>) -> Result<AntigravityFile, LoginError> {
        super::include(&mut self.0, "options", Some(&json!(context.options)));
        let value = auth::refresh(
            context.host,
            &AbortController::new().signal(),
            &self.0,
            Storage::File(context.file),
        )
        .await
        .map_err(LoginError::from_fault)?;
        store::document(value)
    }
}

/// Resources selected by the application for a login operation.
pub struct LoginContext<'a, H> {
    /// Host for file, clock and network access.
    pub host: &'a H,
    /// Application's login file.
    pub file: &'a LoginPlan<AntigravityFile>,
    /// OAuth client and endpoint overrides.
    pub options: &'a AntigravityOptions,
}

impl<H: Host> LoginContext<'_, H> {
    /// Load the grant and determine whether a renewal is required.
    pub async fn admit(&self) -> Result<Admission, LoginError> {
        let store = Storage::File(self.file);
        let snapshot = store
            .read(self.host, &AbortController::new().signal())
            .await
            .map_err(LoginError::from_fault)?;
        match auth::admit(self.host, &json!(self.options), snapshot).map_err(LoginError::from_fault)? {
            auth::Action::Current(file) => Ok(Admission::Current(store::document(file)?)),
            auth::Action::Renew(input) => Ok(Admission::Renew(Renewal(input))),
        }
    }
}
