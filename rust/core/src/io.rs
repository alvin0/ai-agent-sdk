//! Effects supplied by an application or binding. Futures can capture local state.

mod abort;
pub mod bridge;
pub mod executor;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use abort::{AbortController, AbortRegistration, AbortSignal};
pub use serde_json::Value;

use std::{error::Error, fmt};

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse<B> {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: B,
}

/// A byte chunk or a run of consecutive empty chunks.
pub enum ReadChunk {
    Bytes(Vec<u8>),
    Empty(usize),
}

#[expect(async_fn_in_trait, reason = "host futures deliberately have no Send bound")]
pub trait ByteStream {
    /// Whether the HTTP response carries a body. Hosts may use `Option<B>` for nullable bodies.
    fn is_present(&self) -> bool {
        true
    }

    /// Read the next chunk. Dropping the stream releases the underlying body.
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, HostError>;

    /// Hosts can amortize the cost of transferring empty chunks while preserving their count.
    async fn next_chunk_run(&mut self, _max_empty: usize) -> Result<Option<ReadChunk>, HostError> {
        self.next_chunk().await.map(|next| next.map(ReadChunk::Bytes))
    }
}

impl<B: ByteStream> ByteStream for Option<B> {
    async fn next_chunk_run(&mut self, max_empty: usize) -> Result<Option<ReadChunk>, HostError> {
        match self {
            Some(body) => body.next_chunk_run(max_empty).await,
            None => Ok(None),
        }
    }

    fn is_present(&self) -> bool {
        self.as_ref().is_some_and(ByteStream::is_present)
    }

    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, HostError> {
        match self {
            Some(body) => body.next_chunk().await,
            None => Ok(None),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

#[expect(async_fn_in_trait, reason = "host futures deliberately have no Send bound")]
pub trait Host {
    type Body: ByteStream;

    async fn fetch(&self, request: HttpRequest, signal: &AbortSignal) -> Result<HttpResponse<Self::Body>, HostError>;

    /// Fetch and, when a redirect was refused before returning the response,
    /// retain the provider's request ID on this attempt. Defaults to ordinary
    /// fetch with no rejected ID. Successful responses use their own headers.
    async fn fetch_with_evidence(
        &self,
        request: HttpRequest,
        signal: &AbortSignal,
        _rejected_id: &mut Option<String>,
    ) -> Result<HttpResponse<Self::Body>, HostError> {
        self.fetch(request, signal).await
    }
    async fn sleep(&self, ms: u64, signal: &AbortSignal) -> Result<(), HostError>;
    /// Wall-clock milliseconds since the Unix epoch.
    fn now_ms(&self) -> f64;
    /// Monotonic milliseconds for elapsed-time calculations when the host has a separate clock.
    fn monotonic_ms(&self) -> f64 {
        self.now_ms()
    }
    fn random_bytes(&self, output: &mut [u8]) -> Result<(), HostError>;
    async fn call(&self, callback: &str, payload: Value, signal: &AbortSignal) -> Result<Value, HostError>;
    async fn call_bytes_with(
        &self,
        _callback: &str,
        _payload: Value,
        _signal: &AbortSignal,
    ) -> Result<Option<Vec<u8>>, HostError> {
        Err(HostError::Other("byte callback transport is unavailable".into()))
    }
    fn log(&self, level: LogLevel, message: &str);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    Aborted(Value),
    Timeout,
    Redirect(Option<u16>),
    Network(Value),
    Callback(Value),
    Other(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Aborted(reason) => write!(formatter, "operation aborted: {reason}"),
            Self::Redirect(_) => formatter.write_str("provider transport rejected a redirect before following it"),
            Self::Timeout => formatter.write_str("operation timed out"),
            Self::Callback(value) => write!(formatter, "callback failed: {value}"),
            Self::Network(value) => match value.get("message").and_then(Value::as_str).or_else(|| value.as_str()) {
                Some(message) => formatter.write_str(message),
                None => write!(formatter, "{value}"),
            },
            Self::Other(message) => formatter.write_str(message),
        }
    }
}

impl Error for HostError {}

/// Format sixteen random bytes supplied by the host as a version 4 UUID.
pub fn uuid_bytes(bytes: [u8; 16]) -> String {
    let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = bytes;
    let g = (g & 0x0f) | 0x40;
    let i = (i & 0x3f) | 0x80;
    let tail = format!("{k:02x}{l:02x}{m:02x}{n:02x}{o:02x}{p:02x}");
    format!("{a:02x}{b:02x}{c:02x}{d:02x}-{e:02x}{f:02x}-{g:02x}{h:02x}-{i:02x}{j:02x}-{tail}")
}
