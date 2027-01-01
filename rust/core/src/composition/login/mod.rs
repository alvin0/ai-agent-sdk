//! Portable, typed access to the credential writer and revision logic used by the JS binding.
mod documents;
pub mod enrollment;
pub mod transactions;
use crate::{
    io::{AbortController, Host},
    node::auth,
};
pub use documents::*;
use serde::Deserialize;
use serde_json::{Value, json};

/// Stable credential failure suitable for handling a revision conflict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginError {
    /// Stable provider or filesystem code, e.g. CODEX_CREDENTIAL_REVISION_CONFLICT.
    pub code: String,
    /// Device authorization reason when supplied, for example denied or expired.
    pub reason: Option<String>,
    /// Token exchange failure category when known. Permanent failures require a new grant.
    pub kind: Option<String>,
    /// Diagnostic without credential material.
    pub message: String,
}

impl std::fmt::Display for LoginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for LoginError {}

impl LoginError {
    /// Credential store operation failed in the host.
    pub fn host(message: impl Into<String>) -> Self {
        Self {
            reason: None,
            kind: None,
            code: "IO_ERROR".into(),
            message: message.into(),
        }
    }

    /// An invalid absolute URL, matching the URL constructor used by the Codex binding.
    pub fn invalid_url() -> Self {
        Self {
            code: "ERR_INVALID_URL".into(),
            message: "Invalid URL".into(),
            reason: None,
            kind: None,
        }
    }

    pub(crate) fn setting(error: Value) -> Self {
        let uncoded = error.get("code").is_none();
        let mut result = Self::from_fault(error);
        if uncoded {
            result.code = "INVALID_REQUEST".into();
        }
        result
    }

    fn invalid() -> Self {
        Self {
            reason: None,
            kind: None,
            code: "INVALID_CREDENTIAL".into(),
            message: "Invalid credential document".into(),
        }
    }

    pub(crate) fn from_fault(error: Value) -> Self {
        Self {
            kind: error.get("kind").and_then(Value::as_str).map(str::to_owned),
            reason: error.get("reason").and_then(Value::as_str).map(str::to_owned),
            code: error
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("INVALID_CREDENTIAL")
                .to_owned(),
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Credential operation failed")
                .to_owned(),
        }
    }
}

/// Document and the revision required to replace this exact version.
#[derive(Clone, Deserialize)]
pub struct LoginRecord<T> {
    /// Provider login document. Do not log it.
    pub value: T,
    /// Compare-and-swap token. File stores use a digest of the persisted bytes.
    pub revision: String,
}

impl LoginProvider {
    /// Select the configured path without doing I/O. The explicit setting
    /// takes precedence over the environment, then the provider default.
    pub fn select(self, explicit: Option<&str>, environment: Option<&str>) -> Result<String, LoginError> {
        auth::select_path(explicit, environment, self.default_path(), self.name())
            .map(str::to_owned)
            .map_err(LoginError::from_fault)
    }

    /// Construct a validated account-specific path relative to the working directory.
    pub fn account_path(self, name: &str) -> Result<String, LoginError> {
        auth::account_path(self.id(), name, &json!(name)).map_err(LoginError::from_fault)
    }
}

fn text(value: Value) -> Result<String, LoginError> {
    match value {
        Value::String(value) => Ok(value),
        _ => Err(LoginError::invalid()),
    }
}

/// A single file and the platform facts required to arbitrate writers.
pub struct FilePlan {
    location: String,
    provider: LoginProvider,
    windows: bool,
}

impl FilePlan {
    /// Bind a login format and a resolved file location.
    pub fn new(provider: LoginProvider, location: String, windows: bool) -> Self {
        Self {
            provider,
            location,
            windows,
        }
    }

    fn input(&self) -> Value {
        json!({"location":self.location,"windows":self.windows,"provider":self.provider.id()})
    }

    /// Read a credential including its current byte revision. A missing file is empty.
    pub async fn read<T: LoginDocument>(&self, host: &impl Host) -> Result<Option<LoginRecord<T>>, LoginError> {
        let signal = AbortController::new().signal();
        let result = auth::run(host, "read", &self.input(), &signal)
            .await
            .map_err(LoginError::from_fault)?;
        serde_json::from_value(result).map_err(|_| LoginError::invalid())
    }

    /// Read only the byte revision, including for a malformed document.
    pub async fn revision(&self, host: &impl Host) -> Result<Option<String>, LoginError> {
        let signal = AbortController::new().signal();
        let result = auth::run(host, "revision", &self.input(), &signal)
            .await
            .map_err(LoginError::from_fault)?;
        serde_json::from_value(result).map_err(|_| LoginError::invalid())
    }

    /// Commit only when the expected revision matches under the writer lock.
    pub async fn commit<T: LoginDocument>(
        &self,
        host: &impl Host,
        document: &T,
        expected: Option<&str>,
    ) -> Result<String, LoginError> {
        let signal = AbortController::new().signal();
        let mut input = self.input();
        let fields = input.as_object_mut().ok_or_else(LoginError::invalid)?;
        fields.insert(
            "value".into(),
            serde_json::to_value(document).map_err(|_| LoginError::invalid())?,
        );
        fields.insert("expected".into(), json!(expected));
        let mut receipt = auth::run(host, "commit", &input, &signal)
            .await
            .map_err(LoginError::from_fault)?;
        text(receipt.get_mut("revision").ok_or_else(LoginError::invalid)?.take())
    }
}
