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
pub struct Usage {
    /// Prompt tokens.
    pub input_tokens: u64,
    /// Generated tokens.
    pub output_tokens: u64,
    /// Total tokens charged.
    pub total_tokens: u64,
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
        budget: &'static str,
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

    fn from_engine(reason: &Reason) -> Result<Self, Error> {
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
                budget: budget.label(),
                forced_final_answer: *forced_final_answer,
            }),
            Reason::Aborted => Err(Error::Cancelled {
                reason: "aborted".into(),
            }),
            Reason::HistoryLimit { message } => Err(Error::limit("HISTORY_LIMIT", message)),
            Reason::EventBufferOverflow => Err(Error::limit("LEDGER_LIMIT_EXCEEDED", "event buffer exceeded")),
            Reason::Error { failure } => Err(failure.to_error()),
            Reason::HostFailure { .. } => Err(Error::host("host failed during the run")),
        }
    }
}

/// The engine's terminal accounting summary.
#[derive(Clone, Debug)]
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
}

/// Answer and the committed messages of this invocation.
#[derive(Clone, Debug)]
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
    pub report: Report,
    /// Pinned messages shared with the session.
    pub messages: Vec<Arc<Message>>,
}

impl Response {
    pub(in crate::run_engine::session) fn capture(response: response::Response<'_>) -> Result<Self, Error> {
        let outcome = response.outcome.turn.facts;
        let report = response.report;
        Ok(Self {
            text: outcome.text.to_string(),
            reason: EndReason::from_engine(&outcome.reason)?,
            steps: outcome.steps,
            tool_calls: outcome.tool_calls,
            usage: Usage::from(&outcome.evidence.reported),
            report: Report {
                run_id: report.run_id.into(),
                trace_id: report.trace_id.into(),
                duration_ms: report.duration_ms,
                model_calls: report.model_calls.len(),
                authoritative: outcome.evidence.authoritative,
            },
            messages: Vec::new(),
        })
    }
}

/// A public event in publication order.
#[derive(Debug)]
#[non_exhaustive]
pub enum Event {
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
    ToolCall { id: String, name: String },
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
