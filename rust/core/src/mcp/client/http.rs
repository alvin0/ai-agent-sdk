//! MCP HTTP endpoint policy, request headers, response bounds and session continuity.
use super::{
    super::{defaults, options, security},
    CURRENT, McpError, Rpc,
    auth::{self, BearerAuth},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A validated request destination. Redirects are disabled.
#[non_exhaustive]
pub struct HttpOptions {
    /// Optional per-request credential source. Disabled by default.
    pub bearer: Option<BearerAuth>,
    /// Streamable HTTP endpoint.
    pub url: String,
    /// Require a TLS endpoint, enabled by default.
    pub require_https: bool,
    /// Permit private and loopback addresses, disabled by default.
    pub allow_private_network: bool,
    /// Restrict connections to the specified origins. Unrestricted by default.
    pub allowed_origins: Option<Vec<String>>,
    /// Maximum response bytes. Defaults to 16 MiB.
    pub max_transport_bytes: u32,
}

impl HttpOptions {
    /// Set the endpoint and apply the server-safe client defaults.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            bearer: None,
            url: url.into(),
            require_https: true,
            allow_private_network: false,
            allowed_origins: None,
            max_transport_bytes: defaults::TRANSPORT,
        }
    }

    /// Admit a parsed URL and capture the transport limits before opening a socket.
    pub fn admit(self, scheme: &str, host: &str, (origin, credentials): (String, bool)) -> Result<Session, McpError> {
        let facts = json!({"endpoint":{"protocol":format!("{scheme}:"),"hostname":host,
            "origin":origin,"hasCredentials":credentials},"options":{
                "requireHttps":self.require_https,"allowPrivateNetwork":self.allow_private_network,
                "allowedOrigins":self.allowed_origins}});
        security::endpoint(&facts).map_err(McpError::fault)?;
        options::positive_integer(&json!({"field":"maxTransportBytes","value":self.max_transport_bytes}))
            .map_err(McpError::fault)?;
        Ok(Session {
            bearer: self.bearer,
            limit: self.max_transport_bytes,
            session: None,
        })
    }
}

/// A validated HTTP session, with no session id until one is received from a peer.
pub struct Session {
    bearer: Option<BearerAuth>,
    limit: u32,
    session: Option<String>,
}

impl Session {
    /// Parse one complete JSON reply. The nesting limit includes the RPC envelope.
    pub fn decode(bytes: &[u8]) -> Result<Value, McpError> {
        super::parse_message(bytes)?.ok_or_else(|| McpError::new("Invalid MCP reply"))
    }

    /// Headers for an RPC or the optional legacy event stream.
    pub async fn headers(&self, rpc: &Rpc, stream: bool) -> Result<BTreeMap<String, String>, McpError> {
        let mut headers = BTreeMap::new();
        let accept = if stream {
            "text/event-stream"
        } else {
            "application/json, text/event-stream"
        };
        headers.insert("accept".into(), accept.into());
        if !stream {
            headers.insert("content-type".into(), "application/json".into());
        }
        if let Some(version) = &rpc.version {
            headers.insert("mcp-protocol-version".into(), version.clone());
        }
        if let Some(session) = &self.session {
            headers.insert("mcp-session-id".into(), session.clone());
        }
        if rpc.version.as_deref() == Some(CURRENT) && !stream {
            let fields = [("mcp-method", "/method"), ("mcp-name", "/params/name")];
            headers.extend(fields.into_iter().filter_map(|(name, path)| {
                let value = rpc.message.pointer(path)?.as_str()?;
                Some((name.to_owned(), value.to_owned()))
            }));
        }
        if let Some(auth) = &self.bearer
            && let Some(header) = auth.header().await?
        {
            headers.insert("authorization".into(), header);
        }
        Ok(headers)
    }
    /// Decide whether to replay after the initial response. Never call on the replay.
    pub async fn replay(&self, status: u16, challenge: Option<&str>) -> Result<bool, McpError> {
        auth::challenge(self.bearer.as_ref(), status, challenge).await
    }

    /// Reject HTTP errors before publishing a session id.
    pub fn accept(&mut self, status: u16, id: Option<&str>) -> Result<(), McpError> {
        security::redirect(&json!({"status":status,"allowed":false})).map_err(McpError::fault)?;
        if !(200..300).contains(&status) {
            return Err(McpError::new(format!("MCP HTTP request failed with status {status}")));
        }
        if let Some(id) = id {
            self.session = Some(id.to_owned());
        }
        Ok(())
    }

    /// Bound response data before appending it to the body buffer.
    pub fn check(&self, bytes: usize) -> Result<(), McpError> {
        security::body_limit(&json!({"limit":self.limit,"bytes":bytes})).map_err(McpError::fault)?;
        Ok(())
    }
}

impl Rpc {
    /// Whether legacy startup should also subscribe to server notifications.
    pub fn subscribes(&self) -> bool {
        self.message.get("method").and_then(Value::as_str) == Some("notifications/initialized")
    }
}

/// Bounded incremental stream for replies to an MCP POST.
pub struct Replies {
    decoder: crate::http::SseDecoder,
    bytes: usize,
    limit: u32,
}

impl Session {
    /// Check the response media type independently of its parameters.
    pub fn streaming(content_type: Option<&str>) -> bool {
        content_type
            .and_then(|s| s.split(';').next())
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/event-stream"))
    }

    /// Open a response parser with the transport budget for the entire POST.
    pub fn replies(&self) -> Replies {
        let budget = usize::try_from(self.limit).unwrap_or(usize::MAX);
        let limits = crate::http::SseLimits {
            max_events: budget,
            max_event_chars: budget,
            display_name: "MCP".into(),
            ..Default::default()
        };
        Replies {
            decoder: crate::http::SseDecoder::new(&limits),
            bytes: 0,
            limit: self.limit,
        }
    }
}

impl Replies {
    /// Decode each complete event in order. Supply None once on EOF.
    pub fn feed(&mut self, chunk: Option<&[u8]>) -> Result<impl Iterator<Item = Value> + use<>, McpError> {
        let items = self.messages(chunk)?.collect::<Result<Vec<_>, _>>()?;
        Ok(items.into_iter())
    }

    /// Deliver each reply or depth error in order. Stop when the matching
    /// reply arrives, even when a subsequent event has already been read.
    pub fn messages(
        &mut self,
        chunk: Option<&[u8]>,
    ) -> Result<impl Iterator<Item = Result<Value, McpError>> + use<>, McpError> {
        if let Some(input) = chunk {
            self.bytes = self.bytes.saturating_add(input.len());
            security::body_limit(&json!({"limit":self.limit,"bytes":self.bytes})).map_err(McpError::fault)?;
        }
        let events = self.decoder.events(chunk).map_err(|e| McpError::new(e.message))?;
        Ok(events
            .into_iter()
            .filter(|event| event.event.as_deref().is_none_or(|s| s == "message"))
            .filter_map(|event| super::parse_message(event.data.as_bytes()).transpose()))
    }
}
