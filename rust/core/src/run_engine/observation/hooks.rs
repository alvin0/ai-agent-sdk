//! Describe the observation span retained across an admitted callback.
use crate::run_engine::{Completion, Effect, EffectId, report::Status, terminal_gate::Hook as TerminalHook};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::run_engine) enum Hook {
    BeforeStep,
    RequestError,
    ModelCheckpoint,
    ToolCheckpoint,
    AfterToolBatch,
    BeforeCompletion,
    OnTurnEnd,
}

#[derive(Clone, Copy)]
pub(in crate::run_engine) struct Operation {
    pub(in crate::run_engine) id: EffectId,
    pub(in crate::run_engine) kind: Hook,
}

impl Hook {
    pub(in crate::run_engine) const fn name(self) -> &'static str {
        match self {
            Self::BeforeStep => "beforeStep",
            Self::RequestError => "onRequestError",
            Self::ModelCheckpoint | Self::ToolCheckpoint => "checkpoint",
            Self::AfterToolBatch => "afterToolBatch",
            Self::BeforeCompletion => "beforeCompletion",
            Self::OnTurnEnd => "onTurnEnd",
        }
    }

    pub(in crate::run_engine) const fn opens_after_callback(self) -> bool {
        matches!(self, Self::ToolCheckpoint)
    }

    pub(in crate::run_engine) const fn holds_completed_tools(self) -> bool {
        matches!(self, Self::AfterToolBatch)
    }
}

impl Operation {
    pub(in crate::run_engine) fn from_effect(effect: &Effect) -> Option<Self> {
        let (id, kind) = match effect {
            Effect::BeforeStep { id, .. } => (id, Hook::BeforeStep),
            Effect::RequestError { id, .. } => (id, Hook::RequestError),
            Effect::CheckpointModel { id, .. } => (id, Hook::ModelCheckpoint),
            Effect::CheckpointTool { id, .. } => (id, Hook::ToolCheckpoint),
            Effect::AfterToolBatch { id, .. } => (id, Hook::AfterToolBatch),
            Effect::TerminalHook {
                id,
                hook: TerminalHook::BeforeCompletion,
                ..
            } => (id, Hook::BeforeCompletion),
            Effect::TerminalHook {
                id,
                hook: TerminalHook::OnTurnEnd,
                ..
            } => (id, Hook::OnTurnEnd),
            _ => return None,
        };
        Some(Self { id: *id, kind })
    }

    pub(in crate::run_engine) fn settled(self, reply: &Completion) -> Option<Status> {
        let (id, status) = match (self.kind, reply) {
            (Hook::BeforeStep, Completion::StepDecision { id, .. })
            | (Hook::RequestError, Completion::RetryDecision { id, .. })
            | (Hook::BeforeCompletion | Hook::OnTurnEnd, Completion::TerminalDecision { id, .. })
            | (Hook::AfterToolBatch, Completion::HookComplete { id, .. }) => (id, Status::Success),
            (Hook::ModelCheckpoint, Completion::CheckpointModel { id, failure })
            | (Hook::ToolCheckpoint, Completion::ToolCheckpoint { id, failure }) => (
                id,
                if failure.is_some() {
                    Status::Error
                } else {
                    Status::Success
                },
            ),
            (_, Completion::Failure { id, .. }) => (id, Status::Error),
            _ => return None,
        };
        (*id == self.id).then_some(status)
    }
}
