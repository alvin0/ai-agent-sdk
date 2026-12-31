//! Portable HTTP stream decoding.

mod decoder;
mod idle;
mod parser;
#[cfg(feature = "companion-a2a")]
pub(crate) use parser::utf8::Decoder;
mod response;
pub use response::is_event_stream;
mod standalone;
mod terminal;

use crate::io::{AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse};
use std::{collections::VecDeque, error::Error, fmt};

pub use decoder::SseDecoder;
#[cfg(feature = "wire-openai-chat-completions")]
pub(crate) use decoder::packet_data;
pub use standalone::parse_sse;
pub use terminal::TerminalFinish;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SseLimits {
    pub max_events: usize,
    pub max_event_chars: usize,
    pub max_response_bytes: usize,
    pub max_response_chunks: usize,
    /// Maximum time between activity, including time waiting for the consumer to resume.
    pub idle_timeout_ms: u64,
    pub display_name: String,
}

impl Default for SseLimits {
    fn default() -> Self {
        Self {
            max_events: 100_000,
            max_event_chars: 1_048_576,
            max_response_bytes: 32 * 1024 * 1024,
            max_response_chunks: 100_000,
            idle_timeout_ms: 300_000,
            display_name: "provider".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SseError {
    pub code: Box<str>,
    pub message: Box<str>,
    pub status: Option<u16>,
    #[serde(skip)]
    pub host_error: Option<HostError>,
}

impl SseError {
    pub(super) fn new(code: impl Into<Box<str>>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into().into_boxed_str(),
            status: None,
            host_error: None,
        }
    }
}

impl From<HostError> for SseError {
    fn from(error: HostError) -> Self {
        let code = match error {
            HostError::Aborted(_) => "ABORTED",
            HostError::Timeout => "TIMEOUT",
            HostError::Redirect(_) => "HTTP_REDIRECT_REJECTED",
            _ => "TRANSPORT",
        };
        Self {
            code: code.into(),
            message: error.to_string().into_boxed_str(),
            status: match error {
                HostError::Redirect(status) => status,
                _ => None,
            },
            host_error: Some(error),
        }
    }
}

impl fmt::Display for SseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for SseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.host_error.as_ref().map(|error| error as &(dyn Error + 'static))
    }
}

pub(crate) struct ReadSchedule {
    pub(crate) since: Option<f64>,
}

pub struct SseStream<'a, H: Host> {
    host: &'a H,
    signal: AbortSignal,
    body: Option<H::Body>,
    parser: parser::Parser,
    pending: VecDeque<SseEvent>,
    limits: SseLimits,
    idle: idle::IdleDeadline,
    session_reads: bool,
    scheduled: bool,
    bytes: usize,
    chunks: usize,
}

pub async fn open_sse<'a, H: Host>(
    host: &'a H,
    request: HttpRequest,
    limits: SseLimits,
    signal: &AbortSignal,
) -> Result<SseStream<'a, H>, SseError> {
    let origin = response::origin(&request.url).to_owned();
    let HttpResponse { status, headers, body } = signal.race(host.fetch(request, signal)).await?;
    response::validate_status(status, &limits.display_name, &origin)?;
    sse_response(host, HttpResponse { status, headers, body }, limits, signal)
}

/// Decode a response that has already passed the transport's status checks.
pub(crate) fn sse_response<'a, H: Host>(
    host: &'a H,
    response: HttpResponse<H::Body>,
    limits: SseLimits,
    signal: &AbortSignal,
) -> Result<SseStream<'a, H>, SseError> {
    let HttpResponse { headers, body, .. } = response;
    response::validate(&headers, body.is_present(), &limits)?;
    Ok(SseStream {
        host,
        signal: signal.clone(),
        body: Some(body),
        parser: parser::Parser::new(&limits),
        pending: VecDeque::new(),
        session_reads: false,
        scheduled: false,
        idle: idle::IdleDeadline::new(limits.idle_timeout_ms, limits.display_name.clone()),
        limits,
        bytes: 0,
        chunks: 0,
    })
}

impl<H: Host> SseStream<'_, H> {
    /// Provider translators guard their own pulls. Pending body reads use the session deadline.
    pub(crate) fn use_session_deadline(&mut self) {
        self.session_reads = true;
    }

    /// Hand off the next read and optional idle timer together. The timer runs
    /// from the last activity even when the read waits for renewed demand.
    pub(crate) fn schedule_read(&mut self) -> Option<ReadSchedule> {
        if self.body.is_none() || !self.pending.is_empty() {
            return None;
        }
        if self.session_reads {
            return Some(ReadSchedule { since: None });
        }
        let since = self.idle.last_activity()?;
        self.scheduled = true;
        Some(ReadSchedule { since: Some(since) })
    }

    /// Keep delivery subject to the same deadline as the next read.
    pub(crate) async fn deliver<T>(&mut self, enabled: bool, action: impl Future<Output = T>) -> Result<T, SseError> {
        if !enabled || self.session_reads {
            return Ok(action.await);
        }
        let remaining = self.idle.remaining(self.host)?;
        let timer = self.host.sleep(remaining, &self.signal);
        self.idle.read(async { Ok(action.await) }, timer, &self.signal).await
    }

    /// Take an already decoded frame without touching the reader, clocks or timers.
    pub(crate) fn buffered_event(&mut self) -> Option<SseEvent> {
        self.pending.pop_front()
    }

    /// Pull the next event. EOF, failure and dropping the stream all release the body.
    pub async fn next_event(&mut self) -> Result<Option<SseEvent>, SseError> {
        let result = self.read_event().await;
        if result.is_err() {
            self.body = None;
            self.pending = VecDeque::new();
            self.parser = parser::Parser::default();
        }
        result
    }

    async fn read_event(&mut self) -> Result<Option<SseEvent>, SseError> {
        while let Some(body) = &mut self.body {
            if let Some(reason) = self.signal.reason() {
                return Err(HostError::Aborted(reason).into());
            }
            let remaining = if self.session_reads {
                None
            } else if std::mem::take(&mut self.scheduled) {
                Some(self.limits.idle_timeout_ms)
            } else {
                Some(self.idle.remaining(self.host)?)
            };
            if let Some(event) = self.pending.pop_front() {
                return Ok(Some(event));
            }
            let chunk = if let Some(remaining) = remaining {
                self.idle
                    .read(
                        body.next_chunk(),
                        self.host.sleep(remaining, &self.signal),
                        &self.signal,
                    )
                    .await?
            } else {
                self.signal.race(body.next_chunk()).await?
            };
            let Some(chunk) = chunk else {
                self.body = None;
                self.parser.finish(&mut self.pending)?;
                self.parser = parser::Parser::default();
                break;
            };
            self.account_chunk(&chunk)?;
            if !chunk.is_empty() {
                self.idle.touch(self.host);
            }
            let mut comment = || self.idle.touch(self.host);
            self.parser.feed(&chunk, &mut self.pending, &mut comment)?;
        }
        Ok(self.pending.pop_front())
    }

    fn account_chunk(&mut self, chunk: &[u8]) -> Result<(), SseError> {
        self.chunks = self.chunks.saturating_add(1);
        self.bytes = self.bytes.saturating_add(chunk.len());
        if self.chunks > self.limits.max_response_chunks {
            return Err(response::limit_error(
                &self.limits.display_name,
                self.limits.max_response_chunks,
                "chunk",
            ));
        }
        if self.bytes > self.limits.max_response_bytes {
            return Err(response::limit_error(
                &self.limits.display_name,
                self.limits.max_response_bytes,
                "byte",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
