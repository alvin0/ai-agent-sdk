//! A prepared HTTP call drives one or more attempts through the same decoder,
//! byte limits, deadline and error mapping used by the SDK bindings.
mod date;
mod exchange;
pub use super::logs::ProviderResponseLogRecord;
pub use date::http_date_ms;
#[cfg(feature = "js-glue")]
pub(crate) use exchange::binding::{Completion, Dispatch, GenerationExchange, GenerationPlan};
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
mod model;
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub use model::{ModelProtocol, model_stream, named};
mod retry;
#[cfg(all(test, feature = "wire-responses"))]
mod tests;

pub use exchange::{Action, CallFailure, Exchange, InvalidReceipt, Packet, Receipt, Ticket};
pub use retry::Retry;

use super::{
    AbortSignal, BridgeHost, BridgeTask, Emission, Host, PreparedBody, Request, SyncEffects, Value, decode::Codec,
    failure, session::Session,
};
use crate::http::SseLimits;
use std::{cell::Cell, rc::Rc};

/// A header that the host must fill immediately before a send.
/// Its value never appears in a receipt or in a provider event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credential {
    /// Insert a bearer credential in the Authorization header.
    Bearer,
    /// Insert the value in an API key header.
    Header(String),
}

/// Public connection facts for one prepared generation.
pub struct Target {
    /// Fully resolved, validated URL.
    pub url: String,
    /// Origin without the query or path, used in error messages.
    pub origin: String,
    /// Non-secret request headers, in wire order.
    pub headers: Vec<(String, String)>,
    /// A credential held by the application, if required.
    pub credential: Option<Credential>,
}

/// Identity and wire format of one generation request.
pub struct Generation {
    /// Route used for attribution.
    pub provider: String,
    /// Stable provider display name.
    pub display_name: String,
    /// Model identifier used to select protocol behavior.
    pub model: String,
    /// ID of a built-in protocol enabled by a wire feature.
    pub protocol: String,
    /// Protocol-specific translation options.
    pub options: Value,
}

#[derive(serde::Serialize)]
struct Delivery {
    rows: Vec<Value>,
    since: Option<f64>,
}

type ReadSlot = Rc<Cell<Option<Delivery>>>;

/// One prepared operation. No network resources are allocated until its first poll.
pub struct ProviderCall {
    attempts: crate::run_engine::agent::AttemptLog,
    request: Rc<Request>,
    body: Option<PreparedBody>,
    target: Option<Target>,
    retry: Retry,
    before_read: Option<ReadSlot>,
}

impl Request {
    pub(super) fn portable(display_name: String, provider: String, headers: Vec<(String, String)>) -> Self {
        Self {
            display_name,
            provider,
            model: String::new(),
            headers,
            sensitive_header_names: Vec::new(),
            codec: None,
            json: false,
            raw: false,
            log_request: false,
            log_response: false,
            admission: false,
            batch_emits: true,
            host_request_log_body: false,
            error_code: false,
            request_timeout_ms: None,
            request_logger_timeout_ms: None,
            max_request_bytes: usize::try_from(super::policy::MAX_REQUEST_BYTES).unwrap_or(usize::MAX),
            max_error_body_bytes: usize::try_from(super::policy::MAX_ERROR_BYTES).unwrap_or(usize::MAX),
            limits: SseLimits::default(),
        }
    }
}

impl ProviderCall {
    /// Start with an encoded JSON body. Attempts reuse its exact bytes.
    pub fn new(generation: Generation, mut target: Target, encoded: String) -> Self {
        let mut request = Request::portable(
            generation.display_name,
            generation.provider,
            std::mem::take(&mut target.headers),
        );
        request.model = generation.model;
        request.codec = Some(Codec::new(generation.protocol, generation.options));
        let mut call = Self::bound(request, Some(PreparedBody::encoded(encoded)));
        call.target = Some(target);
        call
    }

    /// Limit the serialized request and captured error body independently.
    pub fn body_limits(mut self, request_bytes: usize, error_bytes: usize) -> Self {
        if let Some(request) = Rc::get_mut(&mut self.request) {
            request.max_request_bytes = request_bytes;
            request.max_error_body_bytes = error_bytes;
        }
        self
    }

    /// Request a response log effect for each decoded SSE attempt. Off by default.
    pub fn response_logging(mut self, enabled: bool) -> Self {
        if let Some(request) = Rc::get_mut(&mut self.request) {
            request.log_response = enabled;
        }
        self
    }

    /// Set response budgets and a per-attempt deadline in milliseconds.
    pub fn limits(mut self, limits: SseLimits, timeout: Option<u64>) -> Self {
        if let Some(request) = Rc::get_mut(&mut self.request) {
            request.limits = limits;
            request.request_timeout_ms = timeout;
        }
        self
    }

    /// Retry eligible failures until output beyond provisional usage has been exposed.
    pub fn retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }

    /// Bind clocks and entropy, then drive the exchange with typed receipts.
    pub fn start(self, sync: SyncEffects) -> Exchange {
        let credential = self.target.as_ref().and_then(|target| target.credential.clone());
        Exchange::new(self.task(sync), credential)
    }

    /// Open a call with the captured request of an existing binding.
    pub(super) fn bound(request: impl Into<Rc<Request>>, body: Option<PreparedBody>) -> Self {
        Self {
            request: request.into(),
            body,
            attempts: Default::default(),
            target: None,
            retry: Retry::default(),
            before_read: None,
        }
    }

    /// Expose the exchange through the owned task executor.
    pub(super) fn task(self, sync: SyncEffects) -> BridgeTask {
        BridgeTask::new(sync, |host, signal| async move { self.run(&host, &signal).await })
    }

    /// Perform a bounded series of attempts and forward acknowledged emissions.
    pub(super) async fn run(self, host: &BridgeHost, signal: &AbortSignal) -> Result<Value, Value> {
        if self.target.as_ref().is_some_and(|target| target.credential.is_some()) {
            signal
                .race(host.call("credential", Value::Null, signal))
                .await
                .map_err(|error| failure::host_failure(error, "Credential unavailable".into()))?;
        }
        let mut retries = 0;
        loop {
            let exposed = Cell::new(false);
            let mut attempt = Session::new(host, self.request.clone(), self.body.clone()).target(self.target.as_ref());
            attempt.attempts = self.attempts.clone();
            attempt.schedule_reads = self.before_read.is_some();
            let response = attempt
                .run(signal, async |emission, signal| {
                    let committed = |value: &Value| value.get("type").and_then(Value::as_str) != Some("usage-progress");
                    let visible = match &emission {
                        Emission::Chunk(value) => committed(value),
                        Emission::Batch(values) | Emission::BeforeRead(values, _) => values.iter().any(committed),
                    };
                    exposed.set(exposed.get() || visible);
                    emission.forward(host, signal, &self.before_read).await
                })
                .await;
            let Err(error) = &response else { return response };
            if exposed.get() || signal.reason().is_some() {
                return response;
            }
            let Some(delay) = self.retry.delay(error, retries) else {
                return response;
            };
            retries += 1;
            signal
                .race(host.sleep(delay, signal))
                .await
                .map_err(|error| failure::host_failure(error, "Retry interrupted".into()))?;
        }
    }
}

impl Emission {
    async fn forward(
        self,
        host: &BridgeHost,
        signal: &AbortSignal,
        outbox: &Option<ReadSlot>,
    ) -> Result<(), crate::io::HostError> {
        match self {
            Emission::Chunk(value) => host.emit(value, signal).await,
            Emission::BeforeRead(values, schedule) => match outbox {
                Some(rows) => {
                    rows.set(Some(Delivery {
                        rows: values,
                        since: schedule.since,
                    }));
                    Ok(())
                }
                None => host.emit_batch(values, signal).await,
            },
            Emission::Batch(values) => host.emit_batch(values, signal).await,
        }
    }
}
