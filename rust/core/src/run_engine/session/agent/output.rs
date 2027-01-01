//! Owned results keep no borrow of the live engine.
mod observer;
use super::{Error, Usage};
use crate::{
    model::Message,
    run_engine::{Reason, ToolResult, session::response},
};

use crate::run_engine::report::OwnedUsageReport as RunUsageReport;
use serde_json::Value;
use std::sync::Arc;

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

    pub(in crate::run_engine::session) fn from_engine(
        reason: &Reason,
        fault: Option<&response::TerminalFault<'_>>,
    ) -> Result<Self, Error> {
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
    usage_report: RunUsageReport,
    /// Unique ID of this run.
    pub run_id: String,
    /// Correlation for this run's events.
    pub trace_id: String,
    /// Elapsed time measured by the host.
    pub duration_ms: f64,
    /// Number of model calls in the report.
    pub model_calls: usize,
    /// Only contributions supplied by the estimator. Absent by default.
    pub estimated: Option<Usage>,
    /// Token subtotal used for budgeting, including estimates. Absent if unknown.
    pub budget_tokens: Option<u64>,
    /// Ordered error codes in this report, including accounting diagnostics. Empty by default.
    pub error_codes: Vec<String>,
    /// Physical provider attempts, in model-call and dispatch order.
    pub attempts: Vec<super::AttemptUsage>,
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
    pub(in crate::run_engine::session) outcome: Arc<response::Captured>,
    /// Early budget boundary, absent for ordinary completion or a hard cap.
    pub budget_trigger: Option<super::BudgetTrigger>,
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

impl Response {
    /// Borrow the serializable session outcome, including the turn trace and usage coverage.
    /// Completion is omitted when the mode supplied none.
    pub fn outcome(&self) -> impl serde::Serialize + '_ {
        self.outcome.as_ref()
    }
}

/// Terminal accounting is present even if no answer was produced.
#[derive(Debug)]
pub struct End {
    /// Answer or reason for failure.
    pub result: Result<Response, Error>,
    /// Accounting shared with the session.
    pub report: Arc<Report>,
}

impl Report {
    /// Full bill including coverage and estimates. Absent counters remain absent.
    pub fn usage_report(&self) -> &RunUsageReport {
        &self.usage_report
    }

    pub(in crate::run_engine::session) fn capture(
        report: &crate::run_engine::report::RunReport<'_>,
        steps: u32,
        tool_calls: u32,
    ) -> Arc<Self> {
        let usage_report = report.usage.to_team_report();
        Arc::new(Report {
            run_id: report.run_id.into(),
            trace_id: report.trace_id.into(),
            duration_ms: report.duration_ms,
            model_calls: report.model_calls.len(),
            estimated: usage_report.estimated(),
            budget_tokens: usage_report.budget_tokens(),
            error_codes: report.error_codes(),
            attempts: report.model_calls.iter().flat_map(|call| call.bills()).collect(),
            authoritative: usage_report.authoritative(),
            steps,
            tool_calls,
            usage: usage_report.reported(),
            usage_report,
        })
    }
}

impl End {
    pub(in crate::run_engine::session) fn capture(
        response: response::Response<'_>,
        fault: Option<&response::TerminalFault<'_>>,
    ) -> Self {
        let outcome = response.outcome.turn.facts;
        let report = Report::capture(&response.report, outcome.steps, outcome.tool_calls);
        let reason = match (fault, response.thrown) {
            (Some(response::TerminalFault::HostFailure { .. }), Some(diagnostic)) if diagnostic.name == "HookError" => {
                Err(Error::Hook {
                    code: diagnostic.code().unwrap_or("AGENT_RUN_FAILED").into(),
                    message: diagnostic.message().into(),
                })
            }
            (Some(response::TerminalFault::HostFailure { .. }), Some(diagnostic)) if diagnostic.name == "ToolError" => {
                Err(Error::from_tool_diagnostic(diagnostic))
            }
            _ => EndReason::from_engine(&outcome.reason, fault),
        };
        let result = reason.map(|reason| Response {
            outcome: Arc::new(response.outcome.capture()),
            budget_trigger: match &outcome.reason {
                Reason::BudgetExhausted { trigger, .. } => *trigger,
                _ => None,
            },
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

/// A lifecycle system message emitted during a turn. Opt in with hook_message_events.
#[derive(Debug)]
#[non_exhaustive]
pub struct HookMessageEvent {
    /// Event whose handler returned the message.
    pub hook_event_name: super::HookEvent,
    /// Text reported by the handler.
    pub message: String,
    /// Issuing run.
    pub run_id: String,
    /// Owning conversation.
    pub conversation_id: String,
    /// Absent before a turn starts.
    pub turn: Option<u32>,
    /// Absent before a step starts.
    pub step: Option<u32>,
}

/// A public event in publication order.
#[derive(Debug)]
#[non_exhaustive]
pub enum Event {
    /// A lifecycle hook message.
    HookSystemMessage(String),
    /// A lifecycle message with identity, only when explicitly enabled.
    HookMessage(Box<HookMessageEvent>),
    /// Waiting for clarification.
    UserInputRequest,
    /// Clarification received.
    UserInputResponse,
    /// Permission requested.
    ApprovalRequest,
    /// Interim token counts.
    UsageProgress(Usage),
    /// Partial reasoning.
    ReasoningDelta {
        /// Index of the block in this response.
        index: u64,
        /// Incremental text.
        text: String,
        /// Defaults to unknown for unclassified reasoning.
        kind: crate::run_engine::ReasoningKind,
    },
    /// Image fragment.
    ImageDelta {
        item_id: String,
        media_type: String,
        data: String,
    },
    /// Replacement assistant message.
    AssistantReplacement(Arc<Message>),
    /// Completed reasoning.
    AssistantReasoning {
        /// Completed text.
        text: String,
        /// Defaults to unknown for unclassified reasoning.
        kind: crate::run_engine::ReasoningKind,
    },
    /// Provider tool call.
    AssistantNativeTool(crate::model::ContentBlock),
    /// Compaction started.
    CompactionStart {
        /// Journal identity.
        id: String,
        /// Reason for selecting context.
        trigger: crate::run_engine::CompactionTrigger,
    },
    /// Compaction ended.
    CompactionEnd {
        /// Journal identity.
        id: String,
        /// Committed checkpoint text, absent on failure.
        summary: Option<String>,
        /// Failure message, absent on success.
        error: Option<String>,
        /// Reason pressure checks will be skipped, if any.
        backoff: Option<crate::run_engine::CompactionBackoff>,
        /// Number of steps to wait before another pressure check.
        cooldown_steps: Option<u64>,
    },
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
    TextDelta { index: u64, text: String },
    /// Text of a finished block.
    TextEnd { index: u64, text: String },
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
            Self::HookSystemMessage(_) | Self::HookMessage(_) => "hook-system-message",
            Self::UserInputRequest => "user-input-request",
            Self::UserInputResponse => "user-input-response",
            Self::ApprovalRequest => "approval-request",
            Self::UsageProgress(_) => "usage-progress",
            Self::ReasoningDelta { .. } => "reasoning-delta",
            Self::ImageDelta { .. } => "image-delta",
            Self::AssistantReplacement(_) => "assistant-replacement",
            Self::AssistantReasoning { .. } => "assistant-reasoning",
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

impl crate::run_engine::CompactionTrigger {
    /// Stable trigger name for logs.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Pressure => "pressure",
            Self::ContextOverflow => "context-overflow",
            Self::Manual => "manual",
        }
    }
}

impl crate::run_engine::CompactionBackoff {
    /// Stable backoff name for logs.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::LowSavings => "low-savings",
            Self::UnreachableThreshold => "unreachable-threshold",
        }
    }
}
