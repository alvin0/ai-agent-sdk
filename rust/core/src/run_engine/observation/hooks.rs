//! Describe the observation span retained across an admitted callback.
use super::record::Ended;
use crate::run_engine::{
    Completion, Effect, EffectId, FailureDiagnostic, report::Status, terminal_gate::Hook as TerminalHook,
};
use serde_json::json;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::run_engine) enum Hook {
    BeforeStep,
    RequestError,
    ModelCheckpoint,
    ToolCheckpoint,
    AfterToolBatch,
    BeforeCompletion,
    OnTurnEnd,
    /// A context section with its operation name.
    ContextSection(std::sync::Arc<str>),
    /// A hook that the application registered, with its id or its position.
    Lifecycle(std::sync::Arc<str>),
}

#[derive(Clone)]
pub(in crate::run_engine) struct Operation {
    pub(in crate::run_engine) id: EffectId,
    pub(in crate::run_engine) kind: Hook,
}

impl Hook {
    pub(in crate::run_engine) fn name(&self) -> &str {
        match self {
            Self::BeforeStep => "beforeStep",
            Self::RequestError => "onRequestError",
            Self::ModelCheckpoint | Self::ToolCheckpoint => "checkpoint",
            Self::AfterToolBatch => "afterToolBatch",
            Self::BeforeCompletion => "beforeCompletion",
            Self::OnTurnEnd => "onTurnEnd",
            Self::ContextSection(name) | Self::Lifecycle(name) => name,
        }
    }

    pub(in crate::run_engine) const fn opens_after_callback(&self) -> bool {
        matches!(self, Self::ToolCheckpoint)
    }

    pub(in crate::run_engine) const fn holds_completed_tools(&self) -> bool {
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
            Effect::ResolveContext { id, request } => (id, Hook::ContextSection(request.name.clone())),
            _ => return None,
        };
        Some(Self { id: *id, kind })
    }

    pub(in crate::run_engine) fn settled(&self, reply: &Completion) -> Option<Ended> {
        let (id, ended) = match (&self.kind, reply) {
            (Hook::BeforeStep, Completion::StepDecision { id, .. })
            | (Hook::RequestError, Completion::RetryDecision { id, .. })
            | (Hook::BeforeCompletion | Hook::OnTurnEnd, Completion::TerminalDecision { id, .. })
            | (Hook::AfterToolBatch, Completion::HookComplete { id, .. }) => (id, Status::Success.into()),
            (
                Hook::ModelCheckpoint,
                Completion::CheckpointModel {
                    id,
                    failure,
                    diagnostic,
                },
            )
            | (
                Hook::ToolCheckpoint,
                Completion::ToolCheckpoint {
                    id,
                    failure,
                    diagnostic,
                },
            ) => (id, saved(failure.as_deref(), diagnostic.as_ref())),
            (Hook::ContextSection(_), Completion::ContextResolved { id, reply }) => (
                id,
                Ended {
                    status: reply.status(),
                    error: reply.failure().map(FailureDiagnostic::data),
                },
            ),
            (_, Completion::Failure { id, diagnostic, .. }) => (
                id,
                Ended {
                    status: Status::Error,
                    error: diagnostic.as_ref().map(FailureDiagnostic::data),
                },
            ),
            _ => return None,
        };
        (*id == self.id).then_some(ended)
    }
}

fn saved(failure: Option<&str>, diagnostic: Option<&FailureDiagnostic>) -> Ended {
    let Some(message) = failure else {
        return Status::Success.into();
    };
    let error = diagnostic.map_or_else(
        || json!({ "type": "Error", "message": message }),
        FailureDiagnostic::data,
    );
    Ended {
        status: Status::Error,
        error: Some(error),
    }
}
