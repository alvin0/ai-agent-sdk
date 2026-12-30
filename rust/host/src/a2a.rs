//! Unary A2A JSON-RPC and scoped agent sessions. Requires the companion-a2a feature.
mod server;
use crate::core::a2a::peer::LinkState;
pub use crate::core::a2a::{
    peer::{A2aError, AgentCard, AgentReply, Interface, LinkOptions, ReplyKind, SendMessage},
    server::ServerOptions,
    tasks::{InMemoryTaskStore, PartContent, ServerCallContext, Task, TaskPart, TaskState, TaskStore},
};
use reqwest::{RequestBuilder, Url};
pub use server::AgentServer;
use tokio::time::Instant;

/// A discovered agent with an owned HTTP pool and context cache.
pub struct AgentLink {
    card: AgentCard,
    options: LinkOptions,
    client: reqwest::Client,
    endpoint: Url,
    link: LinkState,
    start: Instant,
}

impl AgentLink {
    /// Discover a JSON-RPC 1.0 interface. Redirects are disabled for both requests.
    pub async fn connect(options: LinkOptions) -> Result<Self, A2aError> {
        let endpoint = url(&options, &options.base_url, "endpoint")?;
        let address = endpoint
            .join(&options.card_path)
            .map_err(|_| A2aError("Invalid A2A card URL".into()))?;
        let base = url(&options, address.as_str(), "card")?;
        let client = crate::client::new().map_err(|_| A2aError("Unable to build A2A client".into()))?;
        let response = send(client.get(base), &options).await?;
        let card: AgentCard = serde_json::from_slice(&response)?;
        let endpoint = url(&options, card.endpoint()?, "interface")?;
        Ok(Self {
            card,
            options,
            client,
            endpoint,
            link: LinkState::default(),
            start: Instant::now(),
        })
    }

    /// Agent id from the card.
    pub fn agent_id(&self) -> &str {
        &self.card.name
    }

    /// The card returned by discovery.
    pub fn agent_card(&self) -> &AgentCard {
        &self.card
    }

    /// Send one request, awaiting a direct message or a task snapshot.
    pub async fn send(&mut self, input: SendMessage) -> Result<AgentReply, A2aError> {
        let time = || self.start.elapsed().as_secs_f64() * 1000.0;
        let mut call = self.link.prepare(input, &self.options, time())?;
        let request = self
            .client
            .post(self.endpoint.clone())
            .header("a2a-version", "1.0")
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .body(std::mem::take(&mut call.body));
        let response = send(request, &self.options).await?;
        self.link.finish(call, &response, (&self.options, time()))
    }
}

fn url(options: &LinkOptions, value: &str, label: &str) -> Result<Url, A2aError> {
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

async fn send(request: RequestBuilder, options: &LinkOptions) -> Result<Vec<u8>, A2aError> {
    let mut response = request
        .send()
        .await
        .map_err(|_| A2aError("A2A transport failed".into()))?;
    if !response.status().is_success() {
        return Err(A2aError(format!(
            "A2A HTTP request failed with status {}",
            response.status().as_u16()
        )));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| A2aError("A2A body read failed".into()))?
    {
        options.check_size(bytes.len().saturating_add(chunk.len()))?;
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
