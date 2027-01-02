#![doc = include_str!("../README.md")]

#[doc(hidden)]
pub use ai_agent_sdk_core as core;

/// Catalog input or output type. Provider extensions are preserved with [ModelModality::from].
pub type ModelModality = InputModality;

mod agent;
pub mod code_mode;
pub use code_mode::ActionFusion;
pub use core::agent_mode::control_names::UNCHANGED_ANSWER_MARKER;
pub use core::code_mode::ActionFusionStep;
pub mod hooks;
pub use agent::context;
pub use agent::execution;
pub use agent::lifecycle::LifecycleScope;
pub use agent::sources::{ToolSource, ToolSourceSnapshotOptions};
pub use core::run_engine::agent::Sampling;
pub use core::run_engine::agent::registry::{ToolCatalog, ToolFilter, ToolRegistrationHandle, ToolRegistry};
pub use core::run_engine::agent::sources::{TOOL_SOURCE_API_VERSION, ToolCatalogSnapshot, ToolSourceSnapshot};
pub use core::run_engine::agent::{DEFAULT_HOOK_TIMEOUT_MS, DEFAULT_STOP_HOOK_CONTINUATION_LIMIT};
pub use core::team::{ToolDepth, filter_tools_by_depth};
pub use core::tool::registry::{TOOL_REGISTRY_ERROR_CODES, ToolRegistryErrorCodes};
pub use hooks::{
    CommandHook, HookDiagnostic, HookRegistration, HooksSettings, HttpHook, LoadHooksSettingsOptions,
    load_hooks_settings,
};
pub mod instructions;
pub mod skills;
#[cfg(feature = "provider-http-codecs")]
pub mod wire;
pub use agent::ContextOptimizer;
pub use agent::approval::{
    ApprovalBroker, ApprovalRequest, ApprovalStateStore, ApprovalSubscription, InteractiveApprovalBroker,
};
pub use agent::{CheckpointContext, CheckpointRequest};
pub use agent::{CompactionRequest, ContextCompactor};
pub use agent::{InteractiveUserInputBroker, UserInputSubscription};
pub use agent::{
    MemoryBinding, MemoryCommitInput, MemoryCommitResult, MemoryLoadResult, MemoryStoreDefinition, MemoryStoreOptions,
    define_memory_store, system_clock,
};
pub use agent::{NextDecision, ToolInterceptor};
pub use core::memory::archive::LogInfo;
pub use core::memory::archive::{ArchiveRequest, ContextOptimizationMetrics};
pub use core::run_engine::agent::controls::{
    AGENT_CONTROL_TOOLS, AgentControlTools, AgentMode, Commentary, CompletionSubmission, TerminalRecovery,
    UserInputAnswer, UserInputChoice, UserInputDecision, UserInputQuestion, UserInputRequest, UserInputRequestId,
    UserInputResponse,
};
pub use core::run_engine::agent::pending::ApprovalDecision;
pub use core::run_engine::agent::{AgentMemory, AgentMemoryItem, AgentMemoryKind, AgentMemorySeed};
pub use core::run_engine::agent::{AgentMemoryConfig, MemoryErrorCode, resolve_memory_config};
pub use core::run_engine::agent::{DenialSource, PermissionDecision, PermissionDenied, PermissionRequest};
pub use core::run_engine::agent::{
    Hook, HookDecision, HookEvent, HookFailurePolicy, HookInput, HookMessageEvent, HookOutput,
};
pub use core::run_engine::agent::{
    HookBatchItem, HookData, HookEnd, HookErrorInfo, HookLoadReason, HookNotification, HookReason, HookSwitch,
    HookTask, HookTool,
};
pub use core::run_engine::agent::{
    HookEntry, HookEvents, HookSnapshot, TerminalRecoveryContext, TurnEndContext, TurnEndDecision,
};
pub use core::run_engine::agent::{MEMORY_STORE_API_VERSION, MemoryDestination, MemoryRequirement, MemoryScope};
pub use core::run_engine::agent::{PostToolDecision, PostToolReview};
pub use core::run_engine::{ModelStage, ToolCall};
/// Validated settings and tool schemas shared by an agent's sessions.
pub type AgentDefinition = core::run_engine::agent::Definition;
pub use agent::team;
pub use agent::{EvidenceReducer, reduce_evidence};
pub use core::accounting::budget::AttemptDispatch;
pub use core::composition::{IntegrationOperation, IntegrationStatus, InvalidIntegrationEvidence, OperationEvidence};
pub use core::memory::compaction_text::COMPACTION_INSTRUCTION;
pub use core::run_engine::ModelFailure;
pub use core::run_engine::agent::{CompactionDecision, resolve_compaction_config, select_compactable_prefix};
pub use core::run_engine::agent::{CompactionEvent, CompactionStep};
pub use core::run_engine::{AttemptStatus, CompactionStatus};
pub use core::tool_output::reduction::{
    EvidenceInput, EvidenceLine, EvidenceModelLimits, EvidenceReason, EvidenceReduction, EvidenceReply,
    EvidenceRequest, EvidenceStatus, ProposedEvidence, diagnostic_line_numbers,
};
pub use team::{Team, TeamBuilder};
#[cfg(feature = "companion-a2a")]
pub mod a2a;
#[cfg(any(feature = "companion-a2a", feature = "companion-mcp"))]
mod evidence;
#[cfg(feature = "http2")]
pub mod http2;
pub mod login;
#[cfg(feature = "companion-mcp")]
pub mod mcp;
pub mod observability;
pub mod runtime;
#[cfg(feature = "companion-sandbox")]
pub mod sandbox;
pub mod spill;
pub use agent::{Agent, AgentBuilder, MemoryStore, RequestError, Run, RunHandle, Session, SessionBuilder, StoreFuture};
pub use agent::{DirectRun, RuntimeAgent, RuntimeAgentError, RuntimeAgentRun, run_agent, run_turn};
pub use agent::{UsageEstimationInput, UsageEstimator, UsagePolicy};
pub use core::history::image_constants::{
    DEFAULT_IMAGE_RETENTION_PLACEHOLDER, MAX_IMAGE_RETENTION_KEEP_LATEST, MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS,
};
pub use core::history::storage::HistoryLimits;
pub use core::run_engine::agent::UsageEstimationReport;
pub use core::run_engine::agent::{Callbacks, CapabilityIdentityConflict};
pub use core::run_engine::agent::{
    DirectEntry, ImageMediaType, content_has_document, content_has_image, project_documents_for_text_model,
    project_images_for_text_model, text_only_document_text, text_only_image_text,
};
/// Counter validation, coverage and logical provider bills.
pub mod usage {
    pub use ai_agent_sdk_core::run_engine::usage_api::*;
}
/// A journal event. Estimates and billed usage use integer token counts.
pub type HistoryEvent = core::run_engine::HistoryEvent<u64, Usage>;
/// Summary and source positions of a completed checkpoint.
pub type SummaryRecord = core::run_engine::SummaryRecord<u64, Usage>;
/// End of one compaction attempt. Optional metrics are absent on failure.
pub type EndRecord = core::run_engine::EndRecord<u64>;
pub use core::leaf::AppIdentity;
pub use core::leaf::{CONTEXT_WINDOW_EXCEEDED_CODE, estimate_embedding_tokens, is_context_window_exceeded_error};
pub use core::memory::archive::{ContextMilestone, ContextOptimizerOptions};
pub use core::model::{ContentBlock, Message};
pub use core::run_engine::ReasoningKind;
pub use core::run_engine::agent::RequestTemplate as SessionCallConfig;
pub use core::run_engine::agent::{
    AGENT_ACCOUNTING_ERROR_CODES, AccountingErrorCodes, AccountingFuture, EndRunOperationInput,
    ModelCallPolicyDecision, ModelInvocationContext, PublicTerminal, RunAccountingPort, StartRunOperationInput,
    TerminalRecord,
};
pub use core::run_engine::agent::{
    AgentRunOutcome, Approval, ApprovalAnswer, AttemptUsage, BatchItem, BeforeStep, Budget, Cancel, Chunk, Clock,
    Compacted, Compaction, CompactionOptions, Content, Coverage, EndReason, Error, Event, Finish, FunctionTool, Limits,
    MemorySnapshot, MemoryWrite, Model, ModelRequest, ModelStream, Moment, OutputFormat, PreparedTool, Random, Report,
    ReportError, Response, RetryDecision, Role, RuntimeSchema, SessionSnapshot, StepAction, StoreOptions, StoredMemory,
    Tool, ToolBudget, ToolChoice, ToolContext, ToolDecision, ToolReview, ToolSchema, Usage, model_stream, tool,
};
pub use core::run_engine::agent::{AutoLimit, FinalAnswer, FinalPrompt, TurnFinalize};
pub use core::run_engine::agent::{BudgetTrigger, GuardLimits, LedgerLimits, ToolBudgetPolicy};
pub use core::run_engine::agent::{
    CallAttempts, CoverageCounts, Delivery, DeliveryBoundary, DeliveryMode, ModelCallReport, OperationCounts,
    OperationStatus, OperationTally, SourceReference, SupportSafeError, TrackedOperationKind,
};
pub use core::run_engine::agent::{
    Document, DocumentSource, Image, ImageDetail, ImageSource, InputModality, InputPolicy, MessageSource, UserInput,
    UserMessage,
};
pub use core::run_engine::agent::{
    ImageBackground, ImageFormat, ImageGeneration, ImageQuality, ImageSize, NativeTool, NativeToolName,
    ProviderOptions, SearchContent, SearchSize, WebSearch, WebSearchLocation,
};
pub use core::run_engine::agent::{ReasoningBlock, ReplayBlock, ReplayState};
pub use core::run_engine::estimate::{
    TruncatedText, estimate_context_tokens, estimate_message_tokens, estimate_text_block_tokens, estimate_text_tokens,
    truncate_middle_to_tokens,
};
pub use core::run_engine::execution::{ToolCompletion, ToolMetadata};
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
pub use core::run_engine::{ToolError, ToolErrorModelInput, tool_error_disposition, tool_failure};
pub use core::run_engine::{ToolErrorRendering, render_tool_error};
pub use core::tool::errors::{TOOL_ERROR_CODES, ToolErrorCodes, ToolErrorDisposition, ToolOutputOverflowPolicy};
pub use runtime::{Observer, Runtime};

pub mod decision;
pub mod embedding;
pub mod testkit;
pub use embedding::{EmbeddingModel, EmbeddingProvider, Purpose};

mod client;
mod node;

use core::io::{AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse, LogLevel, Value};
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
    client: client::Transport,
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

    fn from_client(client: impl Into<client::Transport>) -> Self {
        Self {
            client: client.into(),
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
                let HttpResponse { status, headers, body } = self.client.exchange(request).await?;
                let body = body.map(|response| TokioBody {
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
