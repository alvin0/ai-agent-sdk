//! Typed section resolvers for the existing context wave.
use super::{Cancel, Definition, RequestTemplate};
use crate::run_engine::{
    Completion, EffectId,
    context_wave::{Registration, Reply, Request},
    failure_span::Diagnostic,
};
use serde::Serialize;

/// A registered section name and optional retraction text.
pub type ContextRegistration = Registration;

/// The revision and model-visible text of one named section.
pub type ContextSectionState = crate::run_engine::context_wave::Contents;
/// One committed tool call, including the original provider arguments.
pub type ContextToolTouch = crate::run_engine::context_wave::Touch;

/// Agent and conversation sharing this section.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ContextSectionScope {
    /// Definition id.
    pub agent_id: String,
    /// Stable session identity when inside a conversation.
    pub conversation_id: Option<String>,
}

/// A resolver invocation. A section sees tool calls committed since its last invocation.
#[non_exhaustive]
pub struct ResolveContext {
    /// Step zero before the first request of each turn.
    pub step: u32,
    /// Last resolved state for this turn. None on the first request.
    pub current: Option<ContextSectionState>,
    /// Tool calls in model order.
    pub touches: Vec<ContextToolTouch>,
    /// Keys for isolating state across sessions.
    pub scope: ContextSectionScope,
    /// Cancellation of this run.
    pub cancel: Cancel,
}

impl ContextSectionState {
    /// Set a revision. Reusing the current revision keeps the current text.
    pub fn new(revision: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            revision: revision.into(),
            text: text.into(),
        }
    }
}

impl Definition {
    /// Register a section id, in resolution order, with an optional retraction message.
    pub fn register_context(&mut self, id: String, retraction_text: Option<String>) {
        self.context_sections.push(Registration { id, retraction_text });
    }
}

/// One pending resolve operation. The host hands back a state, retraction or diagnostic.
pub struct ContextCall {
    id: EffectId,
    /// Zero-based registration index.
    pub section: u32,
    /// Arguments for the application.
    pub input: ResolveContext,
}
impl RequestTemplate {
    /// Attach session identity and cancellation to a context effect.
    pub fn context_call(&self, id: EffectId, request: Request, cancel: Cancel) -> ContextCall {
        let scope = ContextSectionScope {
            agent_id: self.definition.id.clone(),
            conversation_id: self.session_id.clone(),
        };
        let input = ResolveContext {
            scope,
            cancel,
            step: request.step,
            current: request.current,
            touches: request.touches,
        };
        ContextCall {
            id,
            section: request.section,
            input,
        }
    }
}

impl ContextCall {
    /// Dispatch a section callback. A resolver error keeps prior text and records a failure.
    pub async fn resolve<F>(self, callback: impl FnOnce(ResolveContext) -> F) -> Completion
    where
        F: Future<Output = Result<Option<ContextSectionState>, super::Error>>,
    {
        let reply = match callback(self.input).await {
            Ok(Some(state)) => Reply::Set { state },
            Ok(None) => Reply::Retract,
            Err(error) => Reply::Unchanged {
                failure: Some(Diagnostic::refused(&error.to_string())),
            },
        };
        Completion::ContextResolved { id: self.id, reply }
    }
}
