mod completion_id;
mod config;
mod decisions;
mod effects;
mod fault;
mod history_event;
pub(super) mod host;
pub(super) mod loose;
pub(in crate::run_engine) mod maintenance;
mod model_failure;
mod outcome;
mod pending;
mod phases;
pub(in crate::run_engine) mod publications;
pub(super) mod supplied;

pub use config::Config;
pub(super) use config::{HookConfig, ToolRegistration};
pub use decisions::{RetryDecision, StepDecision};
pub use effects::{Effect, Launch, ReviewPlan};
pub use fault::Fault;
pub use maintenance::Maintenance;
pub use model_failure::ModelFailure;
pub use outcome::BudgetTrigger;
pub(super) use outcome::{BrokeOff, Reason};
pub use outcome::{Outcome, Proposed};
pub(super) use pending::Pending;

pub(super) use publications::HistoryTarget;

pub use history_event::{EndRecord, HistoryEvent, SummaryRecord};
pub use publications::{
    AssistantContent, CallEnd, CompactionBackoff, CompactionStatus, CompactionTrigger, ContentTiming, Event, ModelEnd,
    ReasoningKind, Step, TextPhase, ToolResult,
};

use super::{
    tool_after::Review,
    tool_batch::{HostValueId, Mode, SlotId},
    tool_policy,
};
use crate::model::{ContentBlock, StreamChunk};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EffectId(pub(super) u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ToolId(pub(super) u32);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCall {
    pub(super) tool_name: String,
    pub(super) tool_call_id: String,
    pub(super) is_error: bool,
}

impl BatchCall {
    pub(super) fn of(call: &ToolCall, is_error: bool) -> Self {
        Self {
            tool_name: call.tool_name.clone(),
            tool_call_id: call.call_id.clone(),
            is_error,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub(super) call_id: String,
    pub(super) tool_name: String,
    pub(super) raw_arguments: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Completion {
    LifecycleAdmission {
        id: EffectId,
        reply: super::lifecycle_hooks::dispatch::Reply,
    },
    MemoryStoreLoaded {
        id: EffectId,
        result: super::session::RuntimeMemoryLoad,
    },
    MemoryStoreSaved {
        id: EffectId,
        result: super::session::RuntimeMemorySave,
    },

    ModelCatalogCaptured {
        id: EffectId,
        snapshot: super::model_catalog::Snapshot,
    },
    ToolSourcesPrepared {
        id: EffectId,
        snapshot: super::session::SourceSnapshot,
    },
    ModelInputResolved {
        id: EffectId,
        model: String,
        modalities: Option<Vec<super::model_modality::Kind>>,
    },
    ProgramContextsResolved {
        id: EffectId,
        replies: Vec<super::context_wave::Reply>,
    },
    ContextResolved {
        id: EffectId,
        reply: super::context_wave::Reply,
    },
    MaintenanceComplete {
        id: EffectId,
        failed: bool,
    },
    OutputValidated {
        id: EffectId,
        valid: bool,
    },
    FinalPrompted {
        id: EffectId,
        message: Option<std::sync::Arc<crate::model::Message>>,
    },
    FinalConfirmed {
        id: EffectId,
        confirmed: bool,
    },
    CheckpointModel {
        id: EffectId,
        failure: Option<String>,
        #[serde(default)]
        diagnostic: Option<super::FailureDiagnostic>,
    },
    Model {
        id: EffectId,
        chunks: Vec<StreamChunk>,
        eof: bool,
        wait: Option<super::turn::ReadReceipt>,
        #[serde(skip)]
        sizes: Vec<usize>,
    },
    ModelClosed {
        id: EffectId,
        close: super::turn::ModelClose,
    },
    /// The time limit of a call passed. `unheard` says that no callback heard of its result.
    ToolDeadline {
        #[serde(default)]
        unheard: bool,
        id: EffectId,
    },
    ToolPrepared {
        id: EffectId,
        preparation: ToolPreparation,
    },
    ToolPolicy {
        id: EffectId,
        receipts: Vec<tool_policy::Receipt>,
    },
    ToolAfter {
        id: EffectId,
        hook: Option<super::lifecycle_hooks::dispatch::Reply>,
        review: Review,
    },
    /// The broker has the question. Its answer can come at any time from now on.
    UserInputOpened {
        id: EffectId,
    },
    UserInputSettled {
        id: EffectId,
        answer: super::deep::clarification::Answer,
    },
    ToolErrorRendered {
        id: EffectId,
        text: Option<String>,
    },
    ToolOutputSpilled {
        id: EffectId,
        record: Option<super::tool_result::spill::Record>,
    },
    ToolCheckpoint {
        id: EffectId,
        failure: Option<String>,
        #[serde(default)]
        diagnostic: Option<super::FailureDiagnostic>,
    },
    ToolStarted {
        id: EffectId,
    },
    ToolsSettled {
        id: EffectId,
        results: Vec<ToolSettlement>,
    },
    StepDecision {
        id: EffectId,
        decision: Option<StepDecision>,
        #[serde(default)]
        events: Vec<Maintenance>,
    },
    RetryDecision {
        id: EffectId,
        #[serde(default)]
        decision: RetryDecision,
        failure: Option<Box<ModelFailure>>,
        #[serde(default)]
        events: Vec<Maintenance>,
    },
    Listened {
        id: EffectId,
    },
    HookComplete {
        id: EffectId,
        hook: Option<super::lifecycle_hooks::dispatch::Reply>,
    },
    TerminalRecovered {
        id: EffectId,
        formatted: Option<String>,
    },
    TerminalDecision {
        id: EffectId,
        decision: Option<super::TerminalDecision>,
        text: Option<String>,
    },
    Tool {
        id: EffectId,
        result: Box<ToolOutcome>,
    },
    Failure {
        id: EffectId,
        error: u32,
        diagnostic: Option<super::FailureDiagnostic>,
        call_id: Option<String>,
        /// The run was aborted before this value arrived.
        #[serde(default)]
        aborted: bool,
        /// The run could not prepare its skills.
        #[serde(default)]
        skills: bool,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ToolPreparation {
    Ready {
        args: HostValueId,
        #[serde(deserialize_with = "host::mode")]
        mode: Mode,
    },
    Failed {
        error: ToolFailure,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolSettlement {
    pub(super) slot: SlotId,
    pub(super) outcome: ToolSettlementOutcome,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum ToolSettlementOutcome {
    TimedOut {
        #[serde(default, deserialize_with = "present")]
        meta: Option<Value>,
        unshared: Option<Box<super::thrown::Thrown>>,
    },
    PipelineTimedOut,
    Result {
        result: Box<ToolOutcome>,
    },
    /// The answer of the callbacks around a body.
    Returned {
        result: supplied::Supplied,
    },
    Fault(super::thrown::Thrown),
    /// A lifecycle hook stopped the run during a call of this program.
    #[serde(skip)]
    Stopped(String),
}

impl ToolSettlementOutcome {
    /// Nothing can replace this result any more.
    pub(super) fn unreviewed(self) -> Self {
        match self {
            Self::TimedOut {
                unshared: Some(thrown), ..
            } => Self::Fault(*thrown),
            Self::Result { mut result } => match result.unshared.take() {
                Some(thrown) => Self::Fault(*thrown),
                None => Self::Result { result },
            },
            outcome => outcome,
        }
    }
}

impl From<ToolOutcome> for ToolSettlementOutcome {
    fn from(result: ToolOutcome) -> Self {
        Self::Result {
            result: Box::new(result),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolOutcome {
    #[serde(skip)]
    pub(super) supplied: Option<Box<ToolResult>>,
    #[serde(default = "budgeted_default")]
    pub(super) admitted: bool,
    #[serde(skip)]
    pub(super) budget_declined: bool,
    #[serde(default)]
    pub(super) error: Option<ToolFailure>,
    #[serde(default)]
    pub(super) facts: u32,
    pub(super) uncaptured_tool: Option<String>,
    #[serde(default)]
    pub(super) content: Option<Vec<ContentBlock>>,
    #[serde(default, deserialize_with = "present")]
    pub(super) meta: Option<Value>,
    #[serde(default)]
    pub(super) object_meta: bool,
    #[serde(default)]
    pub(super) render_error: Option<String>,
    #[serde(default)]
    pub(super) rendered_value: bool,
    #[serde(default, deserialize_with = "present")]
    pub(super) value: Option<Value>,
    #[serde(default)]
    pub(super) additional_context: Vec<ContentBlock>,
    #[serde(default)]
    pub(super) concludes_turn: bool,
    /// Why no history can hold this result. A review can still replace it.
    pub(super) unshared: Option<Box<super::thrown::Thrown>>,
}

/// Public error fields available to the model-facing renderer.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(from = "host::Failure")]
pub struct ToolFailure {
    #[serde(flatten)]
    pub(super) extra: Option<Box<crate::model::ExtraFields>>,
    /// Message safe to deliver to the model.
    pub message: String,
    /// Stable built-in or application error code.
    pub code: String,
}

const fn budgeted_default() -> bool {
    true
}

fn present<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(decoder).map(Some)
}
