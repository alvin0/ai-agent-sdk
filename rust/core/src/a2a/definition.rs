//! Card discovery uses the same URL and security checks as the client.
use super::{
    peer::{A2aError, AgentCard, LinkOptions, SendMessage},
    tasks::Task,
};
use crate::run_engine::agent::{Definition, Image, ImageSource, MessageSource, UserMessage};
use serde::Serialize;
use std::collections::BTreeMap;
use url::Url;

/// Organization operating the service.
#[derive(Serialize)]
pub struct AgentProvider {
    /// Published organization name.
    pub organization: String,
    /// Public website.
    pub url: String,
}

/// Public metadata for a single-skill agent. Optional fields are omitted by default.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AgentCardOptions {
    /// Absolute HTTP or HTTPS endpoint.
    pub url: String,
    /// Defaults to JSONRPC.
    pub protocol_binding: Option<String>,
    /// Defaults to 1.0.0.
    pub version: Option<String>,
    /// Optional publisher.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<AgentProvider>,
    /// Link to public documentation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documentation_url: Option<String>,
    /// Public icon link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    /// Defaults to the definition id.
    pub tags: Option<Vec<String>>,
    /// Example prompts, empty by default.
    pub examples: Vec<String>,
    /// Named protocol-specific security definitions. No authentication advertised by default.
    pub security_schemes: BTreeMap<String, serde_json::Value>,
    /// Alternative sets of required schemes. Empty by default.
    pub security_requirements: Vec<SecurityRequirement>,
    /// Reject plain HTTP endpoints. Disabled by default.
    pub require_https: bool,
}

/// A set of security scheme names and their required scopes.
#[derive(Default, Serialize)]
pub struct SecurityRequirement {
    /// All listed schemes must be satisfied.
    pub schemes: BTreeMap<String, Vec<String>>,
}

impl AgentCardOptions {
    /// Configure one discovery endpoint. No optional fields are set.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            protocol_binding: None,
            version: None,
            provider: None,
            documentation_url: None,
            icon_url: None,
            tags: None,
            examples: Vec::new(),
            security_schemes: BTreeMap::new(),
            security_requirements: Vec::new(),
            require_https: false,
        }
    }
    /// Advertise this agent without exposing its model, instructions or tools.
    pub fn from_definition(&self, def: &Definition) -> Result<AgentCard, A2aError> {
        let mut policy = LinkOptions::new(&self.url);
        policy.require_https = self.require_https;
        let endpoint = url(&policy, &self.url, "interface")?;

        let mut options = serde_json::to_value(self)?;
        if let Some(value) = options.get_mut("url") {
            *value = endpoint.as_str().into();
        }
        AgentCard::configured(
            &def.id,
            def.name.as_deref().unwrap_or(&def.id),
            def.description.as_deref(),
            options,
        )
    }
}

/// Parse and admit a public A2A endpoint, including origin, credential and scheme checks.
pub fn url(options: &LinkOptions, value: &str, label: &str) -> Result<Url, A2aError> {
    let url = Url::parse(value).map_err(|_| A2aError(format!("Invalid A2A {label} URL")))?;
    let credentials = !url.username().is_empty() || url.password().is_some();
    let origin = url.origin().ascii_serialization();
    options.admit(
        label,
        (url.scheme(), url.host_str().unwrap_or_default()),
        (origin, credentials),
    )?;
    Ok(url)
}

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Block {
    Text { text: String },
    Image { source: ImageSource },
}

/// Convert the admitted task to a model turn, preserving its source.
pub fn message(input: &SendMessage, task: &Task) -> Result<UserMessage, A2aError> {
    let blocks: Vec<Block> = serde_json::from_value(input.content())?;
    let user = UserMessage::new().source(MessageSource::A2aMessage {
        context_id: task.context_id.clone(),
        message_id: input.message_id.clone(),
        task_id: Some(task.id.clone()),
    });
    Ok(blocks.into_iter().fold(user, |user, b| match b {
        Block::Text { text } => user.text(text),
        Block::Image { source } => user.image(Image::new(source)),
    }))
}
