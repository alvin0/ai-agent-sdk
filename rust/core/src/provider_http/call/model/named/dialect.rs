//! Typed provider settings. The wire crates own the default dialects.
use super::super::ModelProtocol;
use crate::wire;
use serde_json::{Value, json};

/// OpenAI Responses. Storage is off and no organization or project is sent by default.
#[cfg(feature = "wire-responses")]
#[derive(Clone, Default)]
pub struct OpenAi {
    /// Optional OpenAI-Organization header.
    pub organization: Option<String>,
    /// Optional OpenAI-Project header.
    pub project: Option<String>,
    /// Ask the provider to retain responses. Defaults to false.
    pub store: bool,
    /// An optional prompt cache key.
    pub prompt_cache_key: Option<String>,
}

/// OpenAI Chat Completions and compatible servers.
#[cfg(feature = "wire-openai-chat-completions")]
#[derive(Clone)]
pub struct OpenAiChat {
    /// Optional OpenAI-Organization header.
    pub organization: Option<String>,
    /// Optional OpenAI-Project header.
    pub project: Option<String>,
    /// Select max_completion_tokens instead of the default max_tokens.
    pub completion_tokens: bool,
    /// Include usage in streaming replies. Defaults to true.
    pub stream_usage: bool,
    /// Send the developer role instead of the default system role.
    pub developer_role: bool,
}

#[cfg(feature = "wire-openai-chat-completions")]
impl Default for OpenAiChat {
    fn default() -> Self {
        Self {
            organization: None,
            project: None,
            completion_tokens: false,
            stream_usage: true,
            developer_role: false,
        }
    }
}

/// Anthropic Messages. Defaults to x-api-key, the standard version and no beta features.
#[cfg(feature = "wire-anthropic-messages")]
#[derive(Clone, Default)]
pub struct Anthropic {
    /// Use Authorization with a bearer token instead of x-api-key.
    pub bearer: bool,
    /// Ordered beta features. Defaults to none.
    pub beta: Vec<String>,
    /// Explicit API version. The default comes from the Messages protocol.
    pub version: Option<String>,
    /// Enable ephemeral prompt caching. Defaults to false.
    pub prompt_caching: bool,
}

/// Gemini Interactions. Defaults to x-goog-api-key and no storage.
#[cfg(feature = "wire-gemini-interactions")]
#[derive(Clone, Default)]
pub struct Gemini {
    /// Use Authorization with a bearer token instead of x-goog-api-key.
    pub bearer: bool,
    /// Request server storage of interactions. Defaults to false.
    pub store: bool,
    /// Disable thinking summaries. The protocol default is automatic.
    pub disable_summaries: bool,
}

/// Responses dialect for Codex. The same cache key identifies a session on the wire.
#[cfg(feature = "wire-responses")]
#[derive(Clone)]
pub struct Codex {
    /// Client identity. Defaults to the Codex CLI originator.
    pub originator: Option<String>,
    /// Stable, non-secret cache key. Use a distinct value for each provider instance.
    pub prompt_cache_key: String,
}

#[cfg(feature = "wire-responses")]
impl From<Codex> for Dialect {
    fn from(value: Codex) -> Self {
        Self::Codex(value)
    }
}

/// Protocol choices available with the enabled wire features.
#[derive(Clone)]
#[non_exhaustive]
pub enum Dialect {
    /// Google Cloud Code. Normally set by the Antigravity login.
    Antigravity {
        /// Session override. Generate a UUID when absent.
        session_id: Option<String>,
        /// Client identifier sent to Google.
        user_agent: String,
    },
    /// Copilot wire endpoint and session cache key.
    #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
    Copilot(super::CopilotEndpoint, String),
    /// OpenAI Responses.
    #[cfg(feature = "wire-responses")]
    OpenAi(OpenAi),
    /// ChatGPT-backed Codex generation.
    #[cfg(feature = "wire-responses")]
    Codex(Codex),
    /// OpenAI Chat Completions.
    #[cfg(feature = "wire-openai-chat-completions")]
    OpenAiChat(OpenAiChat),
    /// Anthropic Messages.
    #[cfg(feature = "wire-anthropic-messages")]
    Anthropic(Anthropic),
    /// Gemini Interactions.
    #[cfg(feature = "wire-gemini-interactions")]
    Gemini(Gemini),
}

#[cfg(feature = "wire-responses")]
impl From<OpenAi> for Dialect {
    fn from(value: OpenAi) -> Self {
        Self::OpenAi(value)
    }
}
#[cfg(feature = "wire-openai-chat-completions")]
impl From<OpenAiChat> for Dialect {
    fn from(value: OpenAiChat) -> Self {
        Self::OpenAiChat(value)
    }
}
#[cfg(feature = "wire-anthropic-messages")]
impl From<Anthropic> for Dialect {
    fn from(value: Anthropic) -> Self {
        Self::Anthropic(value)
    }
}
#[cfg(feature = "wire-gemini-interactions")]
impl From<Gemini> for Dialect {
    fn from(value: Gemini) -> Self {
        Self::Gemini(value)
    }
}

impl Dialect {
    pub(super) fn budgets(&self) -> (Option<u32>, Option<u32>) {
        #[cfg(feature = "wire-responses")]
        if matches!(self, Self::Codex(_)) {
            return (
                Some(crate::provider_codex::MAX_TOKENS),
                Some(crate::provider_codex::CONTEXT_WINDOW),
            );
        }
        (None, None)
    }

    pub(super) fn protocol(&self) -> ModelProtocol {
        match self {
            Self::Antigravity { .. } => ModelProtocol::Antigravity,

            #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
            Self::Copilot(endpoint, _) => endpoint.protocol(),
            #[cfg(feature = "wire-responses")]
            Self::OpenAi(_) | Self::Codex(_) => ModelProtocol::Responses,
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::OpenAiChat(_) => ModelProtocol::ChatCompletions,
            #[cfg(feature = "wire-anthropic-messages")]
            Self::Anthropic(_) => ModelProtocol::AnthropicMessages,
            #[cfg(feature = "wire-gemini-interactions")]
            Self::Gemini(_) => ModelProtocol::GeminiInteractions,
        }
    }

    pub(super) fn properties(&self) -> (&'static str, &'static str, &'static str) {
        #[cfg(any(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
        use crate::provider_openai::constants::OPENAI_BASE_URL;
        match self {
            Self::Antigravity { .. } => (
                "antigravity",
                crate::provider_antigravity::constants::BASE_URL,
                crate::provider_antigravity::path::GENERATE,
            ),

            #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
            Self::Copilot(endpoint, _) => ("copilot", crate::provider_copilot::selection::BASE_URL, endpoint.path()),
            #[cfg(feature = "wire-responses")]
            Self::Codex(_) => ("codex", crate::provider_codex::BASE_URL, wire::responses::ENDPOINT_PATH),
            #[cfg(feature = "wire-responses")]
            Self::OpenAi(_) => ("openai", OPENAI_BASE_URL, wire::responses::ENDPOINT_PATH),
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::OpenAiChat(_) => ("openai", OPENAI_BASE_URL, wire::chat::ENDPOINT_PATH),
            #[cfg(feature = "wire-anthropic-messages")]
            Self::Anthropic(_) => (
                "anthropic",
                crate::provider_family::constants::ANTHROPIC_BASE_URL,
                wire::anthropic::ENDPOINT_PATH,
            ),
            #[cfg(feature = "wire-gemini-interactions")]
            Self::Gemini(_) => (
                "gemini",
                crate::provider_family::constants::GEMINI_BASE_URL,
                wire::gemini::ENDPOINT_PATH,
            ),
        }
    }

    pub(super) fn configure(&self, options: &mut Value) {
        match self {
            Self::Antigravity { .. } => {}

            #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
            Self::Copilot(_, key) => put(options, "promptCacheKey", json!(key)),
            #[cfg(feature = "wire-responses")]
            Self::Codex(config) => {
                let overrides = crate::provider_codex::dialect(json!(config.prompt_cache_key));
                if let (Some(options), Some(fields)) = (options.as_object_mut(), overrides.as_object()) {
                    options.extend(fields.clone());
                }
            }
            #[cfg(feature = "wire-responses")]
            Self::OpenAi(openai) => {
                put(options, "store", json!(openai.store));
                if let Some(key) = &openai.prompt_cache_key {
                    put(options, "promptCacheKey", json!(key));
                }
            }
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::OpenAiChat(chat) => {
                if chat.completion_tokens {
                    put(options, "maxTokensField", json!("max_completion_tokens"));
                }
                if chat.developer_role {
                    put(options, "systemRole", json!("developer"));
                }
                put(options, "streamUsage", json!(chat.stream_usage));
            }
            #[cfg(feature = "wire-anthropic-messages")]
            Self::Anthropic(messages) => {
                put(options, "beta", json!(messages.beta));
                put(options, "promptCaching", json!(messages.prompt_caching));
                if let Some(version) = &messages.version {
                    put(options, "version", json!(version));
                }
            }
            #[cfg(feature = "wire-gemini-interactions")]
            Self::Gemini(gemini) => {
                put(options, "store", json!(gemini.store));
                if gemini.disable_summaries {
                    put(options, "thinkingSummaries", json!("none"));
                }
            }
        }
    }

    pub(super) fn bearer(&self) -> bool {
        match self {
            Self::Antigravity { .. } => true,

            #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
            Self::Copilot(..) => true,
            #[cfg(feature = "wire-responses")]
            Self::OpenAi(_) | Self::Codex(_) => true,
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::OpenAiChat(_) => true,
            #[cfg(feature = "wire-anthropic-messages")]
            Self::Anthropic(messages) => messages.bearer,
            #[cfg(feature = "wire-gemini-interactions")]
            Self::Gemini(gemini) => gemini.bearer,
        }
    }

    pub(super) fn account(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Self::Antigravity { .. } => (None, None),

            #[cfg(all(feature = "wire-responses", feature = "wire-openai-chat-completions"))]
            Self::Copilot(..) => (None, None),
            #[cfg(feature = "wire-responses")]
            Self::Codex(_) => (None, None),
            #[cfg(feature = "wire-responses")]
            Self::OpenAi(openai) => (openai.organization.as_deref(), openai.project.as_deref()),
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::OpenAiChat(chat) => (chat.organization.as_deref(), chat.project.as_deref()),
            #[cfg(feature = "wire-anthropic-messages")]
            Self::Anthropic(_) => (None, None),
            #[cfg(feature = "wire-gemini-interactions")]
            Self::Gemini(_) => (None, None),
        }
    }
}

fn put(options: &mut Value, name: &str, value: Value) {
    if let Some(map) = options.as_object_mut() {
        map.insert(name.into(), value);
    }
}
