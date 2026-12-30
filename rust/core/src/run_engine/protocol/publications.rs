use super::super::{Messages, ModelStage};
pub use super::phases::{ReasoningKind, TextPhase};
use super::{Effect, Maintenance, ModelFailure, Outcome, ToolCall, ToolFailure};
use crate::model::{ContentBlock, Message, UsageCounters};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Default, Serialize)]
pub struct Step {
    pub effects: Vec<Effect>,
    #[serde(rename = "modelToolSlots", skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) model_tool_slots: Option<Vec<u32>>,
    #[serde(rename = "retireToolTimers", skip_serializing_if = "Vec::is_empty")]
    pub(in crate::run_engine) retire_tool_timers: Vec<super::SlotId>,
    pub events: Vec<Event>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub maintenance: Vec<Maintenance>,
    pub history: Vec<HistoryEvent>,
    #[serde(skip)]
    pub(in crate::run_engine) replacements: Vec<(usize, HistoryTarget)>,
    #[serde(skip)]
    pub(in crate::run_engine) pending_tool_successes: u64,
    #[serde(skip)]
    pub(in crate::run_engine) injected: Option<std::ops::Range<usize>>,
    #[serde(skip)]
    pub(in crate::run_engine) marker_reply: bool,
    #[serde(skip)]
    pub(in crate::run_engine) implicit_before_step: bool,
    /// The reply of a request that nothing publishes as a message yet.
    #[serde(skip)]
    pub(in crate::run_engine) reply: Option<std::sync::Arc<Message>>,
    /// The output is still to be validated. Its span ends with the reply.
    #[serde(skip)]
    pub(in crate::run_engine) unvalidated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelEnd>,
    #[serde(rename = "modelWaitMs", skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) model_wait_ms: Option<f64>,
    pub done: Option<Outcome>,
    /// How many of the first events come before the start of the run.
    #[serde(skip)]
    pub(in crate::run_engine) opening_events: usize,
    /// How many of the last events come behind the end of the turn.
    #[serde(skip)]
    pub(in crate::run_engine) closing_events: usize,
    /// The abort reached a hook of the turn.
    #[serde(skip)]
    pub(in crate::run_engine) cut_off_hook: bool,
    #[serde(skip)]
    pub(in crate::run_engine) host_failure: Option<super::super::failure_span::HostFailure>,
    #[serde(skip)]
    pub(in crate::run_engine) oversized: Option<Box<Oversized>>,
    #[serde(skip)]
    pub(in crate::run_engine) candidate: Option<Outcome>,
    #[serde(skip)]
    /// How the wait for a person ended.
    pub(in crate::run_engine) wait_end: Option<crate::run_engine::observation::record::Ended>,
}

/// A request over the limit. It opens its step, but no model call.
#[derive(Debug)]
pub(in crate::run_engine) struct Oversized {
    pub(in crate::run_engine) failure: ModelFailure,
    pub(in crate::run_engine) stage: ModelStage,
    pub(in crate::run_engine) messages: Option<Messages>,
}

#[derive(Debug)]
pub(in crate::run_engine) enum HistoryTarget {
    VisibleMessage(String),
    VisiblePrompt(String),
    VisibleSet(Vec<String>),
    StepRow(usize),
}

#[derive(Clone, Debug, Serialize)]
pub struct ModelEnd {
    pub(in crate::run_engine) finish: String,
    pub(in crate::run_engine) authoritative: bool,
    pub(in crate::run_engine) usage: Option<Box<UsageCounters>>,
    /// The same settled evidence that the run charged to its budget.
    #[serde(skip)]
    pub(in crate::run_engine) attempts: Option<Box<crate::run_engine::report::transport::Settlement>>,
    /// The counters as the provider sent them.
    #[serde(skip)]
    pub(in crate::run_engine) streamed: Option<Box<UsageCounters>>,
    /// What is wrong with the usage that the stream sent.
    pub(in crate::run_engine) usage_fault: Option<&'static str>,
    /// Why the run cannot use the reply. The model call itself ended well.
    #[serde(skip)]
    pub(in crate::run_engine) rejected: Option<ModelFailure>,
    #[serde(skip)]
    pub(in crate::run_engine) failure: Option<ModelFailure>,
    #[serde(skip)]
    pub(in crate::run_engine) call: CallEnd,
}

/// How the stream of a model call ended.
#[derive(Clone, Debug)]
pub enum CallEnd {
    /// The last chunk was a finish chunk.
    Finished,
    /// The stream ended without a finish chunk.
    Silent,
    /// The engine closed the stream, perhaps after a finish chunk.
    Closed {
        exhausted: bool,
        finish: Option<String>,
        failure: Option<ModelFailure>,
    },
    /// The stream did not end within the time for its teardown.
    Stuck,
}

impl CallEnd {
    pub(in crate::run_engine) const CLOSED: Self = Self::Closed {
        exhausted: false,
        finish: None,
        failure: None,
    };
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Event {
    HookSystemMessage {
        run_id: String,
        conversation_id: String,
        hook_event_name: &'static str,
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        turn: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        step: Option<u32>,
    },
    UserInputRequest {
        request: Box<super::super::deep::clarification::Request>,
    },
    UserInputResponse {
        request: Box<super::super::deep::clarification::Request>,
        response: super::super::deep::clarification::PublicResponse,
    },
    ApprovalRequest {
        request: Box<super::super::tool_policy::ApprovalRequest>,
    },
    TurnStart {
        turn: u32,
    },
    StepStart {
        turn: u32,
        step: u32,
        #[serde(rename = "forcedFinal", skip_serializing_if = "Option::is_none")]
        forced_final: Option<bool>,
    },
    StepEnd {
        turn: u32,
        step: u32,
    },
    Usage {
        usage: Box<UsageCounters>,
    },
    UsageProgress {
        usage: Box<UsageCounters>,
        #[serde(rename = "attemptId", skip_serializing_if = "Option::is_none")]
        attempt_id: Option<String>,
    },
    TextDelta {
        index: u32,
        text: String,
        phase: TextPhase,
    },
    TextEnd {
        index: u32,
        text: crate::run_engine::text::Text,
        phase: TextPhase,
        #[serde(skip_serializing_if = "Option::is_none")]
        incomplete: Option<bool>,
    },
    ReasoningDelta {
        index: u32,
        text: String,
        #[serde(rename = "reasoningKind")]
        kind: ReasoningKind,
    },
    ImageDelta {
        #[serde(rename = "itemId")]
        item_id: String,
        data: String,
        #[serde(rename = "mediaType")]
        media_type: String,
        #[serde(rename = "partialIndex", skip_serializing_if = "Option::is_none")]
        partial_index: Option<u32>,
    },
    AssistantReplacement {
        from_message_id: String,
        message: Message,
    },
    AssistantMessage {
        message: std::sync::Arc<Message>,
        /// Otherwise the run wrote the answer itself or put an earlier one back.
        #[serde(skip)]
        by_model: bool,
    },
    AssistantText {
        #[serde(flatten)]
        body: Box<AssistantContent>,
        phase: TextPhase,
    },
    AssistantReasoning {
        #[serde(flatten)]
        body: Box<AssistantContent>,
        reasoning_kind: ReasoningKind,
    },
    AssistantNativeTool {
        message_id: String,
        call: ContentBlock,
    },
    ToolCall {
        call: ToolCall,
        /// The run answers the call with an earlier result. Only the span of the call tells it.
        #[serde(skip)]
        recovered: bool,
    },
    ToolResult {
        call: ToolCall,
        result: std::sync::Arc<ToolResult>,
        #[serde(skip_serializing_if = "Option::is_none")]
        undefined_fields: Option<std::sync::Arc<Vec<Vec<String>>>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        dispatched: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        declined: Option<bool>,
        /// The run reused the result of an earlier call with the same arguments.
        #[serde(skip_serializing_if = "Option::is_none")]
        recovered: Option<bool>,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantContent {
    pub(in crate::run_engine) message_id: String,
    pub(in crate::run_engine) text: crate::run_engine::text::Text,
    pub(in crate::run_engine) timing: ContentTiming,
    pub(in crate::run_engine) tool_call_ids: Vec<String>,
    pub(in crate::run_engine) after_tool_call_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContentTiming {
    Standalone,
    BeforeTools,
    AfterTools,
    BetweenTools,
}

impl ContentTiming {
    pub(in crate::run_engine) const fn classify(current: bool, previous: bool) -> Self {
        match (current, previous) {
            (false, false) => Self::Standalone,
            (true, false) => Self::BeforeTools,
            (false, true) => Self::AfterTools,
            (true, true) => Self::BetweenTools,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HistoryEvent {
    User {
        message: std::sync::Arc<Message>,
    },
    Assistant {
        message: std::sync::Arc<Message>,
        #[serde(skip_serializing_if = "Option::is_none")]
        interrupted: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        omitted_images: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<Box<UsageCounters>>,
    },
    CompactionStart {
        compaction_id: String,
        trigger: CompactionTrigger,
        at: String,
    },
    CompactionPrune {
        call_id: String,
        original_seq: u32,
        chars_before: u32,
        chars_after: u32,
    },
    CompactionSummary {
        compaction_id: String,
        summary: String,
        shadowed_seqs: Vec<u32>,
        estimated_tokens_before: f64,
        estimated_tokens_after: f64,
        provider: String,
        model: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<Box<UsageCounters>>,
    },
    CompactionEnd {
        compaction_id: String,
        status: CompactionStatus,
        at: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        threshold_tokens: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        estimated_non_compactable_tokens: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        backoff_reason: Option<CompactionBackoff>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cooldown_steps: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    ToolCall {
        call_id: String,
        name: String,
        raw_arguments: String,
    },
    ToolResult {
        call_id: String,
        message: std::sync::Arc<Message>,
        result: std::sync::Arc<ToolResult>,
        #[serde(skip_serializing_if = "Option::is_none")]
        undefined_fields: Option<std::sync::Arc<Vec<Vec<String>>>>,
    },
}

/// Why a context summary started.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CompactionTrigger {
    /// Input reaches the configured threshold.
    Pressure,
    /// The model rejected a request for exceeding its window.
    ContextOverflow,
    /// Explicit compaction requested by the caller.
    Manual,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
/// A completed attempt either publishes a new checkpoint or records its failure.
pub enum CompactionStatus {
    /// The checkpoint was committed.
    Completed,
    /// The journal retained its previous prefix.
    Failed,
}

/// Why the pressure check is postponed.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CompactionBackoff {
    /// The summary saved too little to warrant immediate repetition.
    LowSavings,
    /// Even the irreducible portion already exceeds the threshold.
    UnreachableThreshold,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    #[serde(skip)]
    pub(in crate::run_engine) invalid: Option<String>,
    #[serde(skip)]
    pub(in crate::run_engine) undefined_fields: Option<std::sync::Arc<Vec<Vec<String>>>>,
    #[serde(flatten, deserialize_with = "super::supplied::extensions")]
    pub(in crate::run_engine) extra: Option<Box<crate::model::ExtraFields>>,
    pub(in crate::run_engine) is_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) error: Option<ToolFailure>,
    #[serde(
        default,
        deserialize_with = "super::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub(in crate::run_engine) value: Option<Value>,
    pub(in crate::run_engine) content: Vec<ContentBlock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) meta: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::run_engine) additional_context: Vec<ContentBlock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) concludes_turn: Option<bool>,
}
