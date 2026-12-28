//! Check each issued effect against its matching typed completion.
use super::{Completion, Effect, EffectId, SlotId, ToolCall};

pub(in crate::run_engine) enum Pending {
    LifecycleAdmission(EffectId),
    Context(EffectId),
    ProgramContexts(EffectId),
    ToolSources(EffectId),
    CaptureCatalog(EffectId),
    MemoryStore(EffectId),
    ModelInput(EffectId),
    Model(EffectId),
    Maintain(EffectId, super::CompactionTrigger),
    CheckpointModel(EffectId),
    CloseModel(EffectId),
    Tool(EffectId, ToolCall),
    ExclusiveProgram(EffectId, SlotId),
    PrepareTool(EffectId, SlotId),
    ToolPolicy(EffectId, SlotId),
    CheckpointTool(EffectId, SlotId),
    ToolAfter(EffectId, SlotId),
    SpillToolOutput(EffectId),
    ToolErrorRendered(EffectId),
    UserInput(EffectId, SlotId),
    UserInputWait(EffectId, SlotId),
    StartTool(EffectId, SlotId),
    ExecuteTool(EffectId, SlotId),
    /// The slot is of a body that starts with this effect.
    SettleTools(EffectId, Option<SlotId>),
    BeforeStep(EffectId),
    ValidateOutput(EffectId),
    FinalPrompt(EffectId),
    FinalConfirmed(EffectId),
    RequestError(EffectId),
    TerminalRecovery(EffectId),
    TerminalHook(EffectId),
    AfterToolBatch(EffectId),
    Listen(EffectId),
}

impl Pending {
    pub(in crate::run_engine) fn from_effect(effect: &Effect) -> Self {
        match effect {
            Effect::LifecycleAdmission { id, .. } => Self::LifecycleAdmission(*id),
            Effect::MemoryStore { id, .. } => Self::MemoryStore(*id),
            Effect::PrepareToolSources { id } => Self::ToolSources(*id),
            Effect::CaptureModelCatalog { id, .. } => Self::CaptureCatalog(*id),
            Effect::ResolveModelInput { id } | Effect::RejectModelInput { id, .. } => Self::ModelInput(*id),
            Effect::ResolveProgramContexts { id, .. } => Self::ProgramContexts(*id),
            Effect::ResolveContext { id, .. } => Self::Context(*id),
            Effect::Maintain { id, trigger } => Self::Maintain(*id, *trigger),
            Effect::Model { id, .. } | Effect::Pull { id } | Effect::DispatchModel { id, .. } => Self::Model(*id),
            Effect::CheckpointModel { id, .. } => Self::CheckpointModel(*id),
            Effect::CloseModel { id, .. } => Self::CloseModel(*id),
            Effect::PrepareTool {
                id,
                slot,
                exclusive_program: true,
                ..
            } => Self::ExclusiveProgram(*id, *slot),
            Effect::PrepareTool { id, slot, .. } => Self::PrepareTool(*id, *slot),
            Effect::ToolPolicy { id, slot, .. } | Effect::ToolPolicyAbort { id, slot, .. } => {
                Self::ToolPolicy(*id, *slot)
            }
            Effect::ToolAfter { id, slot, .. } => Self::ToolAfter(*id, *slot),
            Effect::SpillToolOutput { id, .. } => Self::SpillToolOutput(*id),
            Effect::RenderToolError { id, .. } => Self::ToolErrorRendered(*id),
            Effect::UserInput { id, slot, .. } => Self::UserInput(*id, *slot),
            Effect::UserInputWait { id, slot } => Self::UserInputWait(*id, *slot),
            Effect::CheckpointTool { id, slot, .. } => Self::CheckpointTool(*id, *slot),
            Effect::StartTool {
                id,
                slot,
                settle: Some(_),
                ..
            } => Self::SettleTools(*id, Some(*slot)),
            Effect::StartTool { id, slot, .. } => Self::StartTool(*id, *slot),
            Effect::ExecuteTool { id, slot, .. } => Self::ExecuteTool(*id, *slot),
            Effect::SettleTools { id, .. } => Self::SettleTools(*id, None),
            Effect::RequestError { id, .. } => Self::RequestError(*id),
            Effect::ValidateOutput { id, .. } => Self::ValidateOutput(*id),
            Effect::FinalPrompt { id, .. } => Self::FinalPrompt(*id),
            Effect::FinalConfirmed { id } => Self::FinalConfirmed(*id),
            Effect::BeforeStep { id, .. } => Self::BeforeStep(*id),
            Effect::TerminalRecovery { id, .. } => Self::TerminalRecovery(*id),
            Effect::TerminalHook { id, .. } => Self::TerminalHook(*id),
            Effect::AfterToolBatch { id, .. } => Self::AfterToolBatch(*id),
            Effect::Listen { id } => Self::Listen(*id),
            Effect::Execute { id, call, .. } => Self::Tool(*id, call.clone()),
        }
    }

    pub(in crate::run_engine) fn accepts(&self, reply: &Completion) -> bool {
        matches!(
            (self, reply),
            (Self::LifecycleAdmission(_), Completion::LifecycleAdmission { .. })
                | (Self::Context(_), Completion::ContextResolved { .. })
                | (Self::ProgramContexts(_), Completion::ProgramContextsResolved { .. })
                | (Self::ToolSources(_), Completion::ToolSourcesPrepared { .. })
                | (Self::CaptureCatalog(_), Completion::ModelCatalogCaptured { .. })
                | (
                    Self::MemoryStore(_),
                    Completion::MemoryStoreLoaded { .. } | Completion::MemoryStoreSaved { .. }
                )
                | (Self::ModelInput(_), Completion::ModelInputResolved { .. })
                | (Self::Model(_), Completion::Model { .. })
                | (Self::CloseModel(_), Completion::ModelClosed { .. })
                | (Self::CheckpointModel(_), Completion::CheckpointModel { .. })
                | (Self::Tool(..), Completion::Tool { .. })
                | (
                    Self::PrepareTool(..) | Self::ExclusiveProgram(..),
                    Completion::ToolPrepared { .. }
                )
                | (
                    Self::ToolPolicy(..) | Self::CheckpointTool(..) | Self::ToolAfter(..),
                    Completion::ToolDeadline { .. }
                )
                | (Self::ToolPolicy(..), Completion::ToolPolicy { .. })
                | (Self::ToolAfter(..), Completion::ToolAfter { .. })
                | (Self::SpillToolOutput(_), Completion::ToolOutputSpilled { .. })
                | (Self::ToolErrorRendered(_), Completion::ToolErrorRendered { .. })
                | (Self::UserInput(..), Completion::UserInputOpened { .. })
                | (Self::UserInputWait(..), Completion::UserInputSettled { .. })
                | (Self::CheckpointTool(..), Completion::ToolCheckpoint { .. })
                | (Self::StartTool(..), Completion::ToolStarted { .. })
                | (Self::ExecuteTool(..), Completion::Tool { .. })
                | (Self::SettleTools(..), Completion::ToolsSettled { .. })
                | (Self::AfterToolBatch(_), Completion::HookComplete { .. })
                | (Self::Listen(_), Completion::Listened { .. })
                | (Self::TerminalRecovery(_), Completion::TerminalRecovered { .. })
                | (Self::TerminalHook(_), Completion::TerminalDecision { .. })
                | (Self::RequestError(_), Completion::RetryDecision { .. })
                | (Self::ValidateOutput(_), Completion::OutputValidated { .. })
                | (Self::FinalPrompt(_), Completion::FinalPrompted { .. })
                | (Self::FinalConfirmed(_), Completion::FinalConfirmed { .. })
                | (Self::BeforeStep(_), Completion::StepDecision { .. })
                | (Self::Maintain(..), Completion::MaintenanceComplete { .. })
                | (_, Completion::Failure { .. })
        )
    }

    pub(in crate::run_engine) const fn id(&self) -> EffectId {
        match self {
            Self::LifecycleAdmission(id)
            | Self::Context(id)
            | Self::ProgramContexts(id)
            | Self::ToolSources(id)
            | Self::CaptureCatalog(id)
            | Self::MemoryStore(id)
            | Self::ModelInput(id)
            | Self::Model(id)
            | Self::Maintain(id, _)
            | Self::CheckpointModel(id)
            | Self::CloseModel(id)
            | Self::Tool(id, _)
            | Self::ExclusiveProgram(id, _)
            | Self::PrepareTool(id, _)
            | Self::ToolPolicy(id, _)
            | Self::ToolAfter(id, _)
            | Self::SpillToolOutput(id)
            | Self::ToolErrorRendered(id)
            | Self::UserInput(id, _)
            | Self::UserInputWait(id, _)
            | Self::CheckpointTool(id, _)
            | Self::StartTool(id, _)
            | Self::ExecuteTool(id, _)
            | Self::SettleTools(id, _)
            | Self::ValidateOutput(id)
            | Self::FinalPrompt(id)
            | Self::FinalConfirmed(id)
            | Self::BeforeStep(id)
            | Self::RequestError(id)
            | Self::TerminalRecovery(id)
            | Self::TerminalHook(id)
            | Self::AfterToolBatch(id)
            | Self::Listen(id) => *id,
        }
    }
}
