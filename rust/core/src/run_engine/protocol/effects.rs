//! Typed requests to adapter, tool, and observer capabilities.
use super::{BatchCall, CompactionTrigger, EffectId, ModelFailure, ToolCall, ToolFailure, ToolId, ToolResult};
use crate::model::Message;
use crate::run_engine::{
    self as engine, ModelStage,
    authorization::PolicyId,
    tool_batch::{HostValueId, SlotId},
    tool_policy,
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewPlan {
    Interceptor,
    Lifecycle,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Effect {
    LifecycleAdmission {
        id: EffectId,
        request: Box<engine::lifecycle_hooks::admission::Request>,
        #[serde(skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        agent_type: Option<String>,
        run_id: String,
        conversation_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        turn: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        step: Option<u32>,
    },
    MemoryStore {
        id: EffectId,
        #[serde(flatten)]
        request: engine::session::RuntimeMemoryRequest,
    },
    PrepareToolSources {
        id: EffectId,
    },
    CaptureModelCatalog {
        id: EffectId,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        context_only: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        pair_if_empty: bool,
        /// The model stage suppresses the request's original tool choice.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        disable_choice: bool,
        /// Load implementations for this batch only. Absent for schema or context reads.
        #[serde(skip_serializing_if = "Option::is_none")]
        dispatch: Option<Vec<String>>,
    },
    ResolveModelInput {
        id: EffectId,
    },
    RejectModelInput {
        id: EffectId,
        code: &'static str,
        message: String,
    },
    ResolveProgramContexts {
        id: EffectId,
        requests: Vec<engine::program::context::Request>,
    },
    ResolveContext {
        id: EffectId,
        request: engine::context_wave::Request,
    },
    Maintain {
        id: EffectId,
        trigger: CompactionTrigger,
    },
    Model {
        id: EffectId,
        #[serde(skip_serializing_if = "engine::ModelStage::is_standard")]
        stage: engine::ModelStage,
        #[serde(flatten, serialize_with = "engine::messages::model")]
        messages: engine::Messages,
    },
    Pull {
        id: EffectId,
    },
    CloseModel {
        id: EffectId,
        failure: ModelFailure,
        abort_message: String,
    },
    CheckpointModel {
        id: EffectId,
        #[serde(skip_serializing_if = "engine::ModelStage::is_standard")]
        stage: engine::ModelStage,
        messages: engine::Messages,
    },
    DispatchModel {
        id: EffectId,
        #[serde(skip_serializing_if = "engine::ModelStage::is_standard")]
        stage: engine::ModelStage,
        request: EffectId,
    },

    PrepareTool {
        #[serde(rename = "exclusiveProgram", skip_serializing_if = "std::ops::Not::not")]
        exclusive_program: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        mode: Option<engine::tool_batch::Mode>,
        /// Apply the requested mode if any of these host expressions match. Empty means unconditional.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        mode_if_matched: Vec<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pipeline: Option<engine::tool_deadline::ToolDeadline>,
        id: EffectId,
        slot: SlotId,
        tool: ToolId,
        call: ToolCall,
        turn: u32,
        step: u32,
    },
    ToolPolicy {
        id: EffectId,
        slot: SlotId,
        actions: Vec<tool_policy::Effect>,
    },
    ToolAfter {
        id: EffectId,
        #[serde(skip_serializing_if = "Option::is_none")]
        hook: Option<engine::lifecycle_hooks::dispatch::Wave>,
        slot: SlotId,
        args: HostValueId,
        policies: Vec<PolicyId>,
        result: Box<ToolResult>,
        /// The call was cancelled. The callbacks hear of it, and nobody reads their answer.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        cut: bool,
    },
    UserInput {
        id: EffectId,
        slot: SlotId,
        request: Box<engine::deep::clarification::Request>,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u32>,
    },
    /// Wait for the answer to the question that the broker has.
    UserInputWait {
        id: EffectId,
        slot: SlotId,
    },
    RenderToolError {
        id: EffectId,
        failure: ToolFailure,
    },
    SpillToolOutput {
        id: EffectId,
        request: Box<engine::tool_result::spill::Request>,
    },
    ToolPolicyAbort {
        id: EffectId,
        code: &'static str,
        slot: SlotId,
        message: String,
    },
    CheckpointTool {
        id: EffectId,
        slot: SlotId,
        args: HostValueId,
        call: ToolCall,
    },
    StartTool {
        id: EffectId,
        #[serde(skip_serializing_if = "Option::is_none")]
        settle: Option<Vec<SlotId>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        retain: Option<bool>,
        slot: SlotId,
        args: HostValueId,
        #[serde(skip_serializing_if = "Option::is_none")]
        deadline: Option<engine::tool_deadline::ToolDeadline>,
        #[serde(skip_serializing_if = "Option::is_none")]
        around: Option<Vec<engine::authorization::PolicyId>>,
        action: Launch,
        step: u32,
        turn: u32,
    },
    SettleTools {
        id: EffectId,
        slots: Vec<SlotId>,
        /// An error ends the batch, so the calls have to stop.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        cut: bool,
    },
    ValidateOutput {
        id: EffectId,
        text: String,
    },
    /// Ask the caller for the instruction that lets the model confirm an answer.
    FinalPrompt {
        id: EffectId,
        #[serde(flatten)]
        proposed: super::outcome::Proposed,
    },
    /// Ask the caller whether the answer is confirmed.
    FinalConfirmed {
        id: EffectId,
    },
    BeforeStep {
        #[serde(skip)]
        projection: Option<std::sync::Arc<crate::memory::archive::ProjectionInput>>,
        id: EffectId,
        #[serde(skip_serializing_if = "ModelStage::is_standard")]
        stage: ModelStage,
        turn: u32,
        step: u32,
        work_step: u32,
        messages: Vec<std::sync::Arc<Message>>,
    },
    RequestError {
        id: EffectId,
        step: u32,
        turn: u32,
        failure: ModelFailure,
        consecutive_failures: u32,
        retries: u32,
    },
    TerminalRecovery {
        id: EffectId,
        context: Box<engine::session::TerminalRecoveryContext>,
    },
    TerminalHook {
        id: EffectId,
        hook: engine::TerminalHook,
        /// Filled from the same published candidate when the consumer is a typed host.
        #[serde(skip)]
        candidate: Option<Box<engine::agent::TurnEndContext>>,
        can_continue: bool,
    },
    /// The consumer of the events reacts, or lets the run go on.
    Listen {
        id: EffectId,
    },
    AfterToolBatch {
        id: EffectId,
        /// An abort cut off the batch. The hook still hears about it.
        #[serde(skip)]
        late: bool,
        invoke: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        hook: Option<engine::lifecycle_hooks::dispatch::Wave>,
        /// The place of the batch in the run, for the lifecycle hooks.
        #[serde(skip_serializing_if = "Option::is_none")]
        position: Option<engine::lifecycle_hooks::results::Position>,
        calls: Vec<BatchCall>,
    },
    ExecuteTool {
        id: EffectId,
        slot: SlotId,
        tool: ToolId,
        call: ToolCall,
        step: u32,
        turn: u32,
    },
    Execute {
        id: EffectId,
        call: ToolCall,
        step: u32,
        turn: u32,
    },
}

/// The scheduler has already resolved grants, selected the wrapper and
/// reserved the settlement ticket. A rejection never opens a host body.
#[derive(Clone, Debug)]
pub struct Launch {
    pub(in crate::run_engine) program: Option<engine::program::Attachment>,
    pub(in crate::run_engine) wrapped: bool,
}

impl Serialize for Launch {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use engine::{host_executor::WireAction, program::Attachment};
        let key = if self.wrapped { "around" } else { "launch" };
        match &self.program {
            Some(Attachment::Rejected { code, message }) => {
                let value = serde_json::json!({
                    "kind": "result",
                    "result": {"admitted": false, "error": {"code": code, "message": message}}
                });
                WireAction::<(), (), _>::Finish { value }.serialize(serializer)
            }
            Some(attachment) => WireAction::call(key, (attachment,)).serialize(serializer),
            None => WireAction::call(key, [0u8; 0]).serialize(serializer),
        }
    }
}
