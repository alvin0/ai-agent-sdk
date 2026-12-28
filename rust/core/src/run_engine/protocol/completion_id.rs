use super::{Completion, EffectId};

impl Completion {
    pub(in crate::run_engine) const fn id(&self) -> EffectId {
        match self {
            Self::MemoryStoreLoaded { id, .. }
            | Self::MemoryStoreSaved { id, .. }
            | Self::ModelCatalogCaptured { id, .. }
            | Self::ToolSourcesPrepared { id, .. }
            | Self::LifecycleAdmission { id, .. }
            | Self::ModelInputResolved { id, .. }
            | Self::ContextResolved { id, .. }
            | Self::ProgramContextsResolved { id, .. }
            | Self::MaintenanceComplete { id, .. }
            | Self::OutputValidated { id, .. }
            | Self::FinalPrompted { id, .. }
            | Self::FinalConfirmed { id, .. }
            | Self::Model { id, .. }
            | Self::ModelClosed { id, .. }
            | Self::CheckpointModel { id, .. }
            | Self::Tool { id, .. }
            | Self::ToolDeadline { id, .. }
            | Self::ToolPrepared { id, .. }
            | Self::ToolPolicy { id, .. }
            | Self::ToolAfter { id, .. }
            | Self::UserInputOpened { id }
            | Self::UserInputSettled { id, .. }
            | Self::ToolOutputSpilled { id, .. }
            | Self::ToolErrorRendered { id, .. }
            | Self::ToolCheckpoint { id, .. }
            | Self::ToolStarted { id }
            | Self::ToolsSettled { id, .. }
            | Self::StepDecision { id, .. }
            | Self::RetryDecision { id, .. }
            | Self::Listened { id }
            | Self::HookComplete { id, .. }
            | Self::TerminalRecovered { id, .. }
            | Self::TerminalDecision { id, .. }
            | Self::Failure { id, .. } => *id,
        }
    }
}
