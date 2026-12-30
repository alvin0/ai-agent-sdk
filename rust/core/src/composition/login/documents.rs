//! Login documents exchanged with the Node SDK. A grant is secret and deliberately
//! has no Debug representation.
use crate::node::{antigravity_paths, auth_paths};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

/// A provider's stored credential format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoginProvider {
    /// Codex OAuth tokens and login identity.
    Codex,
    /// A Copilot GitHub grant. Exchanged API tokens remain in memory.
    Copilot,
    /// Antigravity grant and project selection.
    Antigravity,
}

impl LoginProvider {
    /// Stable provider identifier used for storage.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Copilot => "copilot",
            Self::Antigravity => "antigravity",
        }
    }

    /// Provider display name used in store errors.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Copilot => "Copilot",
            Self::Antigravity => "Antigravity",
        }
    }

    /// Environment variable consulted in the absence of an explicit path.
    pub const fn environment(self) -> &'static str {
        match self {
            Self::Codex => auth_paths::CODEX_AUTH_PATH_ENV,
            Self::Copilot => auth_paths::COPILOT_AUTH_PATH_ENV,
            Self::Antigravity => antigravity_paths::ANTIGRAVITY_AUTH_PATH_ENV,
        }
    }

    /// Location relative to the application directory when no override is supplied.
    pub const fn default_path(self) -> &'static str {
        match self {
            Self::Codex => auth_paths::DEFAULT_CODEX_AUTH_PATH,
            Self::Copilot => auth_paths::DEFAULT_COPILOT_AUTH_PATH,
            Self::Antigravity => antigravity_paths::DEFAULT_ANTIGRAVITY_AUTH_PATH,
        }
    }
}

/// A serializable provider credential with a fixed file layout.
pub trait LoginDocument: Clone + Serialize + DeserializeOwned + Send + Sync + 'static {
    /// The provider defining the document and default location.
    const PROVIDER: LoginProvider;
}

/// Presence of a nullable field in an existing login. Explicit nulls survive
/// read-modify-write, while absent fields remain absent.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LoginField<T> {
    /// A stored value.
    Value(T),
    /// An explicit JSON null.
    Null,
    /// No key in this version of the document.
    #[default]
    #[serde(skip)]
    Missing,
}

impl<T> LoginField<T> {
    fn missing(&self) -> bool {
        matches!(self, Self::Missing)
    }

    /// Borrow the field when populated.
    pub fn value(&self) -> Option<&T> {
        if let Self::Value(value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// Borrow the populated field for an update.
    pub fn value_mut(&mut self) -> Option<&mut T> {
        if let Self::Value(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

/// A Codex login document. Fields default to absent for compatibility with legacy files.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct CodexFile {
    /// Authentication mode, typically chatgpt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_mode: Option<String>,
    /// Login identity retained across refreshes.
    #[serde(rename = "loginId", skip_serializing_if = "Option::is_none")]
    pub login_id: Option<String>,
    /// Alternative API credential. ChatGPT logins explicitly store null.
    #[serde(rename = "OPENAI_API_KEY", default, skip_serializing_if = "LoginField::missing")]
    pub api_key: LoginField<String>,
    /// OAuth tokens, when present.
    #[serde(default, skip_serializing_if = "LoginField::missing")]
    pub tokens: LoginField<CodexTokens>,
    /// RFC 3339 refresh timestamp.
    #[serde(default, skip_serializing_if = "LoginField::missing")]
    pub last_refresh: LoginField<String>,
    /// Preserve additional fields from the issuer.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Codex tokens as issued by the authorization server.
#[derive(Clone, Serialize, Deserialize)]
pub struct CodexTokens {
    /// Original ID token.
    pub id_token: String,
    /// Current access token.
    pub access_token: String,
    /// Refresh grant, replaced on rotation.
    pub refresh_token: String,
    /// Account selected by the user, if known.
    #[serde(default, skip_serializing_if = "LoginField::missing")]
    pub account_id: LoginField<String>,
    /// Additional token fields.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl LoginDocument for CodexFile {
    const PROVIDER: LoginProvider = LoginProvider::Codex;
}

/// GitHub authorization persisted by a Copilot device login.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotFile {
    /// Storage version, currently 1.
    pub version: u32,
    /// GitHub credential consumed by the API token exchange.
    pub github: GitHubGrant,
    /// OAuth application identifier, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Original login timestamp, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obtained_at: Option<String>,
    /// Account metadata and any unrecognized fields.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A GitHub device grant, distinct from a Copilot API token.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubGrant {
    /// GitHub access token.
    pub token: String,
    /// Issuer-supplied token type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_type: Option<String>,
    /// Granted scopes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

impl LoginDocument for CopilotFile {
    const PROVIDER: LoginProvider = LoginProvider::Copilot;
}

/// Google OAuth tokens and the project for Antigravity requests.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntigravityFile {
    /// Storage version, currently 1.
    pub version: u32,
    /// OAuth application identifier.
    pub client_id: String,
    /// Selected project.
    pub project_id: String,
    /// Timestamp when the login was obtained.
    pub obtained_at: String,
    /// Renewable credentials.
    pub tokens: AntigravityTokens,
    /// Optional login identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_id: Option<String>,
    /// Account metadata and additional fields retained on refresh.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Renewable Google OAuth credential.
#[derive(Clone, Serialize, Deserialize)]
pub struct AntigravityTokens {
    /// Current access token.
    pub access_token: String,
    /// Long-lived refresh token.
    pub refresh_token: String,
    /// Expiry in Unix milliseconds.
    pub expires_at: u64,
}

impl LoginDocument for AntigravityFile {
    const PROVIDER: LoginProvider = LoginProvider::Antigravity;
}
