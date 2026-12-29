//! Owned results keep no borrow of the live engine.
use super::Error;
use crate::{
    model::{Message, UsageCounters},
    run_engine::{Reason, ToolResult, session::response},
};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

/// Token counts reported by the provider. See Report::authoritative for coverage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Usage {
    /// Prompt tokens.
    pub input_tokens: u64,
    /// Generated tokens.
    pub output_tokens: u64,
    /// Total tokens charged.
    pub total_tokens: u64,
}

impl Usage {
    /// Count a provider's prompt and completion tokens.
    pub const fn new(input_tokens: u64, output_tokens: u64) -> Self {
        Self {
            input_tokens,
            output_tokens,
            total_tokens: input_tokens.saturating_add(output_tokens),
        }
    }
}

impl From<&UsageCounters> for Usage {
    fn from(raw: &UsageCounters) -> Self {
        fn count(value: &Option<Value>) -> u64 {
            value
                .as_ref()
                .and_then(|v| v.as_u64().or_else(|| v.as_f64()?.to_string().parse().ok()))
                .unwrap_or_default()
        }
        let input_tokens = count(&raw.input_tokens);
        let output_tokens = count(&raw.output_tokens);
        Self {
            input_tokens,
            output_tokens,
            total_tokens: raw.total_tokens.as_ref().map_or_else(
                || input_tokens.saturating_add(output_tokens),
                |_| count(&raw.total_tokens),
            ),
        }
    }
}

/// The final state of a turn that returned an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EndReason {
    /// A normal answer.
    Completed,
    /// The provider stopped at its output limit.
    MaxTokens,
    /// A tool concluded the run.
    ConcludedByTool(String),
    /// The engine exhausted a named budget.
    BudgetExhausted {
        budget: super::Budget,
        forced_final_answer: bool,
    },
    /// The provider omitted usage needed to enforce a budget.
    UsageUnavailable,
}

impl EndReason {
    /// Stable name for logs.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::MaxTokens => "max-tokens",
            Self::ConcludedByTool(_) => "concluded-by-tool",
            Self::BudgetExhausted { .. } => "budget-exhausted",
            Self::UsageUnavailable => "usage-unavailable",
        }
    }

    fn from_engine(reason: &Reason, fault: Option<&response::TerminalFault<'_>>) -> Result<Self, Error> {
        if let Some(fault) = fault {
            return Err(fault.error());
        }
        match reason {
            Reason::Completed => Ok(Self::Completed),
            Reason::MaxTokens => Ok(Self::MaxTokens),
            Reason::ConcludedByTool { tool_name } => Ok(Self::ConcludedByTool(tool_name.clone())),
            Reason::UsageUnavailable { .. } => Ok(Self::UsageUnavailable),
            Reason::BudgetExhausted {
                budget,
                forced_final_answer,
                ..
            } => Ok(Self::BudgetExhausted {
                budget: *budget,
                forced_final_answer: *forced_final_answer,
            }),
            Reason::Aborted => Err(Error::Cancelled {
                reason: "aborted".into(),
            }),
            Reason::Error { failure } => Err(failure.to_error()),
            Reason::HistoryLimit { .. } | Reason::EventBufferOverflow | Reason::HostFailure { .. } => {
                Err(Error::host("missing terminal diagnosis"))
            }
        }
    }
}

/// The engine's terminal accounting summary.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Report {
    /// Unique ID of this run.
    pub run_id: String,
    /// Correlation for this run's events.
    pub trace_id: String,
    /// Elapsed time measured by the host.
    pub duration_ms: f64,
    /// Number of model calls in the report.
    pub model_calls: usize,
    /// Whether the engine has complete usage information.
    pub authoritative: bool,
    /// All reported tokens, including interrupted calls.
    pub usage: Usage,
    /// Number of steps attempted.
    pub steps: u32,
    /// Number of tool calls charged.
    pub tool_calls: u32,
}

/// Answer and the committed messages of this invocation.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Response {
    /// Text projected by the engine.
    pub text: String,
    /// Why the engine stopped.
    pub reason: EndReason,
    /// Total steps, including a forced answer.
    pub steps: u32,
    /// Number of tools charged.
    pub tool_calls: u32,
    /// Cumulative token counters.
    pub usage: Usage,
    /// Run accounting.
    pub report: Arc<Report>,
    /// Pinned messages shared with the session.
    pub messages: Vec<Arc<Message>>,
}

/// Terminal accounting is present even if no answer was produced.
#[derive(Debug)]
pub struct End {
    /// Answer or reason for failure.
    pub result: Result<Response, Error>,
    /// Accounting shared with the session.
    pub report: Arc<Report>,
}

impl End {
    pub(in crate::run_engine::session) fn capture(
        response: response::Response<'_>,
        fault: Option<&response::TerminalFault<'_>>,
    ) -> Self {
        let outcome = response.outcome.turn.facts;
        let report = response.report;
        let report = Arc::new(Report {
            run_id: report.run_id.into(),
            trace_id: report.trace_id.into(),
            duration_ms: report.duration_ms,
            model_calls: report.model_calls.len(),
            authoritative: outcome.evidence.authoritative,
            steps: outcome.steps,
            tool_calls: outcome.tool_calls,
            usage: Usage::from(&outcome.evidence.reported),
        });
        let result = EndReason::from_engine(&outcome.reason, fault).map(|reason| Response {
            text: outcome.text.to_string(),
            reason,
            steps: report.steps,
            tool_calls: report.tool_calls,
            usage: report.usage,
            report: report.clone(),
            messages: Vec::new(),
        });
        Self { result, report }
    }
}

/// A public event in publication order.
#[derive(Debug)]
#[non_exhaustive]
pub enum Event {
    /// A lifecycle hook message.
    HookSystemMessage(String),
    /// Waiting for clarification.
    UserInputRequest,
    /// Clarification received.
    UserInputResponse,
    /// Permission requested.
    ApprovalRequest,
    /// Interim token counts.
    UsageProgress(Usage),
    /// Partial reasoning.
    ReasoningDelta { index: u32, text: String },
    /// Image fragment.
    ImageDelta {
        item_id: String,
        media_type: String,
        data: String,
    },
    /// Replacement assistant message.
    AssistantReplacement(Arc<Message>),
    /// Completed reasoning.
    AssistantReasoning(String),
    /// Provider tool call.
    AssistantNativeTool(crate::model::ContentBlock),
    /// Compaction started.
    CompactionStart { id: String },
    /// Compaction ended.
    CompactionEnd { id: String },
    /// A future extension can preserve its name without stopping delivery.
    Other { kind: &'static str },
    /// A run began.
    AgentStart,
    /// An operation began.
    SpanStart { name: String },
    /// The turn began.
    TurnStart { turn: u32 },
    /// A model step began.
    StepStart { step: u32, forced_final: bool },
    /// Incremental text at a content block index.
    TextDelta { index: u32, text: String },
    /// Text of a finished block.
    TextEnd { index: u32, text: String },
    /// Usage of the current call.
    Usage(Usage),
    /// A committed assistant message.
    AssistantMessage(Arc<Message>),
    /// The assistant's visible text.
    AssistantText(String),
    /// A tool call was announced.
    ToolCall {
        id: String,
        name: String,
        arguments: Result<Value, String>,
    },
    /// The corresponding result, including recoverable failures.
    ToolResult { id: String, result: Arc<ToolResult> },
    /// The step ended.
    StepEnd { step: u32 },
    /// An operation ended.
    SpanEnd,
    /// The turn ended.
    TurnEnd,
    /// No more events will be published.
    AgentEnd,
}

impl Event {
    /// Stable name for logging and language bindings.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::HookSystemMessage(_) => "hook-system-message",
            Self::UserInputRequest => "user-input-request",
            Self::UserInputResponse => "user-input-response",
            Self::ApprovalRequest => "approval-request",
            Self::UsageProgress(_) => "usage-progress",
            Self::ReasoningDelta { .. } => "reasoning-delta",
            Self::ImageDelta { .. } => "image-delta",
            Self::AssistantReplacement(_) => "assistant-replacement",
            Self::AssistantReasoning(_) => "assistant-reasoning",
            Self::AssistantNativeTool(_) => "assistant-native-tool",
            Self::CompactionStart { .. } => "compaction-start",
            Self::CompactionEnd { .. } => "compaction-end",
            Self::Other { kind } => kind,
            Self::AgentStart => "agent-start",
            Self::SpanStart { .. } => "span-start",
            Self::TurnStart { .. } => "turn-start",
            Self::StepStart { .. } => "step-start",
            Self::TextDelta { .. } => "text-delta",
            Self::TextEnd { .. } => "text-end",
            Self::Usage(_) => "usage",
            Self::AssistantMessage(_) => "assistant-message",
            Self::AssistantText(_) => "assistant-text",
            Self::ToolCall { .. } => "tool-call",
            Self::ToolResult { .. } => "tool-result",
            Self::StepEnd { .. } => "step-end",
            Self::SpanEnd => "span-end",
            Self::TurnEnd => "turn-end",
            Self::AgentEnd => "agent-end",
        }
    }
}

impl ToolResult {
    /// Result before rendering, if present.
    pub fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }

    /// Failure code and message returned to the model.
    pub fn failure(&self) -> Option<(&str, &str)> {
        self.error.as_ref().map(|e| (e.code.as_str(), e.message.as_str()))
    }
}
