//! Native Tokio host for the portable agent SDK.
//!
//! ```
//! use ai_agent_sdk::{Agent, Chunk, Error, Finish, ModelRequest, model_stream};
//!
//! # async fn example() -> Result<(), Error> {
//! let helper = Agent::builder("helper").model("mock", "m-1").build()?;
//! let mut session = helper.session().model_provider("mock", |_: ModelRequest| {
//!     model_stream([Chunk::text_end(0, "Hello"), Chunk::Finish(Finish::Stop)])
//! }).open()?;
//! let answer = session.run("Hi").await?;
//! assert_eq!(answer.text, "Hello");
//! # Ok(())
//! # }
//! ```

#[doc(hidden)]
pub use ai_agent_sdk_core as core;

mod agent;
pub use agent::ContextCompactor;
pub use agent::team;
pub use agent::{EvidenceReducer, reduce_evidence};
pub use core::composition::{IntegrationOperation, IntegrationStatus, InvalidIntegrationEvidence, OperationEvidence};
pub use core::memory::compaction_text::COMPACTION_INSTRUCTION;
pub use core::run_engine::CompactionStatus;
pub use core::run_engine::agent::{CompactionDecision, select_compactable_prefix};
pub use core::run_engine::agent::{CompactionEvent, CompactionStep};
pub use core::tool_output::reduction::{
    EvidenceInput, EvidenceLine, EvidenceModelLimits, EvidenceReason, EvidenceReduction, EvidenceReply,
    EvidenceRequest, EvidenceStatus, ProposedEvidence, diagnostic_line_numbers,
};
pub use team::{Team, TeamBuilder};
pub mod login;
pub mod runtime;
pub mod spill;
pub use agent::{Agent, AgentBuilder, MemoryStore, RequestError, Run, Session, SessionBuilder, StoreFuture};
pub use core::history::image_constants::{
    DEFAULT_IMAGE_RETENTION_PLACEHOLDER, MAX_IMAGE_RETENTION_KEEP_LATEST, MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS,
};
pub use core::history::storage::HistoryLimits;
/// A journal event. Estimates and billed usage use integer token counts.
pub type HistoryEvent = core::run_engine::HistoryEvent<u64, Usage>;
/// Summary and source positions of a completed checkpoint.
pub type SummaryRecord = core::run_engine::SummaryRecord<u64, Usage>;
/// End of one compaction attempt. Optional metrics are absent on failure.
pub type EndRecord = core::run_engine::EndRecord<u64>;
pub use core::leaf::{CONTEXT_WINDOW_EXCEEDED_CODE, estimate_embedding_tokens, is_context_window_exceeded_error};
pub use core::model::{ContentBlock, Message};
pub use core::run_engine::ReasoningKind;
pub use core::run_engine::agent::{
    Approval, ApprovalAnswer, AttemptUsage, BatchItem, BeforeStep, Budget, Cancel, Chunk, Clock, Compacted, Compaction,
    Content, Coverage, EndReason, Error, Event, Finish, FunctionTool, Limits, MemorySnapshot, MemoryWrite, Model,
    ModelRequest, ModelStream, Moment, OutputFormat, PreparedTool, Random, Report, Response, RetryDecision, Role,
    SessionSnapshot, StepAction, StoreOptions, StoredMemory, Tool, ToolBudget, ToolChoice, ToolContext, ToolDecision,
    ToolReview, ToolSchema, Usage, model_stream, tool,
};
pub use core::run_engine::agent::{Image, ImageDetail, ImageSource};
pub use core::run_engine::agent::{ReasoningBlock, ReplayBlock, ReplayState};
pub use core::run_engine::estimate::{
    TruncatedText, estimate_context_tokens, estimate_message_tokens, estimate_text_block_tokens, estimate_text_tokens,
    truncate_middle_to_tokens,
};
pub use core::run_engine::retention::{
    ImagePersistence, ImageRetention, ImageRetentionInfo, ImageRetentionMetrics, ImageRetentionSnapshot,
};
pub use core::run_engine::{CompactionBackoff, CompactionTrigger, ToolMode, ToolResult};
pub use core::run_engine::{
    History, HistorySnapshot, HistoryWrite, normalize_tool_pairing, project_history_surface, project_messages,
};
pub use core::run_engine::{
    HistoryAppend, HistoryEntry, HistoryReplacement, HistorySequence, HistorySurfaceNode, SurfaceOp,
};
pub use runtime::{Observer, Runtime};

pub mod decision;
pub mod embedding;
pub use embedding::{EmbeddingModel, EmbeddingProvider, Purpose};

mod client;
mod node;

use core::io::{AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse, LogLevel, Value};
use reqwest::{Client, Method};
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type CallbackFuture = Pin<Box<dyn Future<Output = Result<Value, HostError>>>>;
type Callback = Box<dyn Fn(Value, AbortSignal) -> CallbackFuture>;

/// A reusable HTTP client and local callback registry. Run its futures on a
/// current-thread Tokio runtime or a `LocalSet`.
/// System certificates are read once per process and shared with other SDK clients.
/// Restart the process to pick up changes to the system trust store.
pub struct TokioHost {
    client: Client,
    callbacks: HashMap<String, Callback>,
    started: Instant,
    files: node::skill::Files,
    journal_files: node::journal::Files,
}

impl TokioHost {
    /// Create a host with its own connection pool and no redirects.
    pub fn new() -> Result<Self, HostError> {
        client::new().map(Self::from_client)
    }

    fn from_client(client: Client) -> Self {
        Self {
            client,
            callbacks: HashMap::new(),
            started: Instant::now(),
            files: node::skill::Files::default(),
            journal_files: node::journal::Files::default(),
        }
    }

    /// Claim the file opened by the journal filesystem operation.
    pub fn take_journal_file(&self, path: &std::path::Path) -> Option<tokio::fs::File> {
        self.journal_files.take(path)
    }

    pub fn with_callback(
        mut self,
        name: impl Into<String>,
        callback: impl AsyncFn(Value, AbortSignal) -> Result<Value, HostError> + 'static,
    ) -> Self {
        let callback = Rc::new(callback);
        self.callbacks.insert(
            name.into(),
            Box::new(move |payload, signal| {
                let callback = Rc::clone(&callback);
                Box::pin(async move { callback(payload, signal).await })
            }),
        );
        self
    }
}

pub struct TokioBody {
    response: Option<reqwest::Response>,
    signal: AbortSignal,
}

impl ByteStream for TokioBody {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, HostError> {
        let Some(response) = &mut self.response else {
            return Ok(None);
        };
        let result = self
            .signal
            .race(async {
                response
                    .chunk()
                    .await
                    .map(|chunk| chunk.map(|bytes| bytes.to_vec()))
                    .map_err(network_error)
            })
            .await;
        if !matches!(result, Ok(Some(_))) {
            self.response = None;
        }
        result
    }
}

impl Host for TokioHost {
    type Body = Option<TokioBody>;

    async fn fetch(&self, request: HttpRequest, signal: &AbortSignal) -> Result<HttpResponse<Self::Body>, HostError> {
        signal
            .race(async {
                let method = Method::from_bytes(request.method.as_bytes())
                    .map_err(|error| HostError::Other(error.to_string()))?;
                let head = method == Method::HEAD;
                let mut builder = self.client.request(method, request.url);
                for (name, value) in request.headers {
                    builder = builder.header(name, value);
                }
                if let Some(body) = request.body {
                    builder = builder.body(body);
                }

                let response = builder.send().await.map_err(network_error)?;
                let status = response.status().as_u16();
                let headers = response
                    .headers()
                    .iter()
                    .map(|(name, value)| {
                        let value: String = value.as_bytes().iter().copied().map(char::from).collect();
                        (name.to_string(), value)
                    })
                    .collect();
                let body = (!head && !matches!(status, 101 | 103 | 204 | 205 | 304)).then(|| TokioBody {
                    response: Some(response),
                    signal: signal.clone(),
                });

                Ok(HttpResponse { status, headers, body })
            })
            .await
    }

    async fn sleep(&self, ms: u64, signal: &AbortSignal) -> Result<(), HostError> {
        signal
            .race(async {
                tokio::time::sleep(Duration::from_millis(ms)).await;
                Ok(())
            })
            .await
    }

    fn now_ms(&self) -> f64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(duration) => duration.as_secs_f64() * 1000.0,
            Err(error) => -error.duration().as_secs_f64() * 1000.0,
        }
    }

    fn random_bytes(&self, output: &mut [u8]) -> Result<(), HostError> {
        getrandom::fill(output).map_err(|error| HostError::Other(error.to_string()))
    }

    fn monotonic_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    async fn call(&self, callback: &str, payload: Value, signal: &AbortSignal) -> Result<Value, HostError> {
        signal
            .race(async {
                if let Some(run) = self.callbacks.get(callback) {
                    run(payload, signal.clone()).await
                } else if let Some(name) = callback.strip_prefix("node.skill.") {
                    self.files.call(name, &payload).await
                } else if let Some(name) = callback.strip_prefix("journal.fs.") {
                    self.journal_files.call(name, &payload).await
                } else if let Some(name) = callback.strip_prefix("runtimeJournal.") {
                    Box::pin(node::journal_runtime::call(self, name, &payload, signal)).await
                } else {
                    node::call(callback, payload).await
                }
            })
            .await
    }

    fn log(&self, level: LogLevel, message: &str) {
        eprintln!("[{level:?}] {message}");
    }
}

fn network_error(error: reqwest::Error) -> HostError {
    if error.is_timeout() {
        HostError::Timeout
    } else {
        HostError::Network(Value::from(error.without_url().to_string()))
    }
}
