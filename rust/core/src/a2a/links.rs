//! Link negotiation and bounded HTTP and stream policies.
pub use super::messages::OUTPUT_MODES;
use super::{
    messages::field,
    peer::{A2aError, AgentCard, LinkOptions},
    policy,
};
use serde_json::json;

/// Default deadline in milliseconds.
pub const DEADLINE: u32 = 2_147_483_647;
/// Default cancellation grace period in milliseconds.
pub const TEARDOWN: u32 = 30_000;
/// Maximum events in a default stream.
pub const EVENTS: u32 = 10_000;
/// Default stream content allowance in bytes.
pub const STREAM_BYTES: u32 = 8_388_608;
/// Support-safe diagnostic data. Never include the error thrown by user code.
pub const UNLINK_FAILURE: [&str; 3] = ["A2A_UNLINK_FAILED", "a2a-unlink", "A2A link removal failed"];

/// First stream budget exceeded by an update.
#[derive(Clone, Copy)]
pub enum Breach {
    /// Number of observed updates.
    Events,
    /// Cumulative bytes of admitted updates.
    Bytes,
}
impl Breach {
    pub(super) fn code(self) -> u32 {
        match self {
            Self::Events => 1,
            Self::Bytes => 2,
        }
    }
    /// Input field containing the limit that was exceeded.
    pub const fn field(self) -> &'static str {
        match self {
            Self::Events => "maxStreamEvents",
            Self::Bytes => "maxStreamBytes",
        }
    }
    pub(super) fn message(self, events: u32, bytes: u32) -> String {
        let count = match self {
            Self::Events => events,
            Self::Bytes => bytes,
        };
        self.describe(&count.to_string())
    }
    /// Public diagnostic preserving the host's number formatting.
    pub fn describe(self, count: &str) -> String {
        let unit = match self {
            Self::Events => "event",
            Self::Bytes => "byte",
        };
        format!("A2A stream exceeds the {count}-{unit} limit")
    }
}

/// Exactly one source is needed, including for injected clients.
pub fn source(count: u8) -> Result<(), A2aError> {
    if count != 1 {
        return Err(A2aError(
            "createA2AAgentLink requires exactly one of client, agentCard, or baseUrl".into(),
        ));
    }
    Ok(())
}

impl LinkOptions {
    /// Check positive budgets even when there is no HTTP endpoint.
    pub fn validate_limits(&self) -> Result<(), A2aError> {
        for (name, count) in [
            ("timeoutMs", self.timeout_ms),
            ("teardownTimeoutMs", self.teardown_timeout_ms),
            ("maxStreamEvents", self.max_stream_events),
            ("maxStreamBytes", self.max_stream_bytes),
            ("historyLength", self.history_length.unwrap_or(1)),
            ("maxContexts", self.max_contexts),
            ("contextTtlMs", self.context_ttl_ms),
            ("maxRequestBytes", self.max_request_bytes),
            ("maxResponseBytes", self.max_response_bytes),
            ("maxTransportBytes", self.max_transport_bytes),
        ] {
            if count == 0 {
                return Err(A2aError(format!("{name} must be a positive integer")));
            }
        }
        Ok(())
    }

    /// Resolve a supplied id for a client that has no card.
    pub fn direct_id(&self) -> Result<String, A2aError> {
        self.id(None)
    }
    fn id(&self, card: Option<&AgentCard>) -> Result<String, A2aError> {
        let id = linked_id(
            self.agent_id.as_ref(),
            || Ok(card.map(|c| &c.name)),
            || Ok::<_, A2aError>(&self.base_url),
        )?;
        policy::key(&json!(id), "A2A linked agent id", false).map_err(A2aError)?;
        Ok(id.clone())
    }

    /// Resolve the linked id and select streaming only when configured or advertised.
    pub fn resolve(&mut self, card: &AgentCard) -> Result<String, A2aError> {
        let id = self.id(Some(card))?;
        self.streaming.get_or_insert_with(|| {
            card.fields
                .get("capabilities")
                .and_then(|v| v.get("streaming"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or_default()
        });
        Ok(id)
    }
    /// Attach a bearer credential on calls to this agent. It is never sent during card discovery.
    pub fn bearer(&mut self, token: &str) {
        self.service_parameters
            .insert("authorization".into(), format!("Bearer {token}"));
    }
    /// Verify whether to follow a redirect before validating the next endpoint.
    pub fn redirect(&self, status: u16, hop: u32, location: Option<&str>) -> Result<Option<String>, A2aError> {
        let decision = policy::redirect(&json!({"allowed":self.allow_redirects,"status":status,
        "hop":hop,"location":location}));
        if let Some(error) = field(&decision, "error").as_str() {
            return Err(A2aError(error.into()));
        }
        Ok(field(&decision, "location").as_str().map(str::to_owned))
    }
}
/// Update an owned request after validating a new destination. No credentials cross origins.
pub fn redirected(request: &mut crate::io::HttpRequest, status: u16, cross_origin: bool) {
    if cross_origin {
        request.headers.clear();
    }
    let plan = policy::redirect_method(&json!({"method":request.method,"status":status,"streaming":false}));
    if field(&plan, "get") == true {
        request.method = "GET".into();
        request.body = None;
        request.headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type") && !name.eq_ignore_ascii_case("content-length")
        });
    }
}
/// Agent cards require at least one advertised interface.
pub fn interfaces(count: usize) -> Result<(), A2aError> {
    if count == 0 {
        return Err(A2aError("A2A Agent Card must advertise at least one interface".into()));
    }
    Ok(())
}

// The optional sources are lazy because caller-provided cards may have observable getters.
pub(crate) fn linked_id<T, E>(
    configured: Option<T>,
    advertised: impl FnOnce() -> Result<Option<T>, E>,
    base: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if let Some(id) = configured {
        return Ok(id);
    }
    match advertised()? {
        Some(id) => Ok(id),
        None => base(),
    }
}

/// First outcome of removing a team registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UnlinkStatus {
    /// The registration was removed.
    Unlinked,
    /// The first removal failed. No further removal will be attempted.
    Failed,
}
/// Content-free result returned even after a failed first attempt.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkReport {
    /// Outcome of the first operation.
    pub status: UnlinkStatus,
    /// True on subsequent calls, even after failure.
    pub already_unlinked: bool,
    /// Diagnostic without the underlying team error. Absent on success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<super::dispose::DisposeError>,
}
impl UnlinkStatus {
    /// Public protocol name for this outcome.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unlinked => "unlinked",
            Self::Failed => "failed",
        }
    }
    /// Report the original outcome with the current invocation flag.
    pub fn report(self, already_unlinked: bool) -> UnlinkReport {
        let error = (self == Self::Failed).then(|| {
            let [code, stage, message] = UNLINK_FAILURE;
            super::dispose::DisposeError {
                code,
                stage,
                message,
                usage_coverage: Default::default(),
                possibly_billed_attempts_without_usage: 0,
            }
        });
        UnlinkReport {
            status: self,
            already_unlinked,
            error,
        }
    }
}
