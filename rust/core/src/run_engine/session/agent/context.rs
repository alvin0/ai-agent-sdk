//! Typed section resolvers for the existing context wave.
use super::{Cancel, Definition, Error, RequestTemplate};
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

impl ContextSectionScope {
    /// The unscoped bucket used by a direct turn without trace identity.
    pub fn unscoped() -> Self {
        Self {
            agent_id: String::new(),
            conversation_id: None,
        }
    }

    /// Identify a conversation for a resolver used outside a session.
    pub fn new(agent: impl Into<String>, conversation: impl Into<String>) -> Self {
        Self {
            agent_id: agent.into(),
            conversation_id: Some(conversation.into()),
        }
    }
}

impl ResolveContext {
    /// Prepare an initial resolve at step zero with no prior revision or touches.
    pub fn new(scope: ContextSectionScope) -> Self {
        Self {
            step: 0,
            current: None,
            touches: Vec::new(),
            scope,
            cancel: Cancel::new(),
        }
    }
}

impl Definition {
    pub(super) fn check_context(rows: &[Registration]) -> Result<(), Error> {
        use crate::agent_definition::{context_constants::CONTEXT_SECTION_INVALID, section};
        let mut seen = std::collections::HashSet::new();
        for row in rows {
            if !section::valid_id(&row.id) {
                return Err(Error::limit(
                    CONTEXT_SECTION_INVALID,
                    format!("context section id must be kebab-case, received '{}'", row.id),
                ));
            }
            section::register(&mut seen, &row.id).map_err(|msg| Error::limit(CONTEXT_SECTION_INVALID, msg))?;
        }
        Ok(())
    }

    /// Bind resolver handles by section id. An override keeps the original position.
    /// Sections unique to the session follow the definition, in registration order.
    pub fn bind_context<T: Clone>(&mut self, base: &[T], overrides: Vec<(Registration, T)>) -> Result<Vec<T>, Error> {
        if self.context_sections.len() != base.len() {
            return Err(Error::config("missing context section resolver"));
        }
        if overrides.is_empty() {
            return Ok(base.to_vec());
        }
        let (extra, callbacks): (Vec<_>, Vec<_>) = overrides.into_iter().unzip();
        Self::check_context(&extra)?;
        let index = crate::agent_definition::section::select(
            self.context_sections
                .iter()
                .enumerate()
                .map(|(i, r)| (r.id.as_str(), i)),
            extra
                .iter()
                .enumerate()
                .map(|(i, r)| (r.id.as_str(), i + self.context_sections.len())),
        );
        let mut handles = base.to_vec();
        handles.extend(callbacks);
        self.context_sections.extend(extra);
        self.context_sections = index
            .iter()
            .filter_map(|i| self.context_sections.get(*i).cloned())
            .collect();
        Ok(index.into_iter().filter_map(|i| handles.get(i).cloned()).collect())
    }
}

impl Registration {
    /// A named resolver registration. A missing retraction selects the SDK notice.
    pub fn new(id: String, retraction_text: Option<String>) -> Self {
        Self { id, retraction_text }
    }

    /// Identifier used for replacement and retraction.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Optional custom retraction text.
    pub fn retraction_text(&self) -> Option<&str> {
        self.retraction_text.as_deref()
    }
}

impl RequestTemplate {
    /// Preserve the exact caller text for this request sequence only. It follows any skill catalog.
    pub fn with_additional_instructions(&self, text: impl Into<String>) -> Result<Self, Error> {
        use crate::agent_definition::{instruction_constants::RUN_ADDITIONAL_INSTRUCTIONS_INVALID, section};
        let text = text.into();
        if !section::valid_overlay(&text) {
            return Err(Error::limit(
                RUN_ADDITIONAL_INSTRUCTIONS_INVALID,
                "Run additional instructions are invalid",
            ));
        }
        let mut target = self.clone();
        target.replace_system(Self::system_for(&self.definition, Some(&text))?);
        target.overlay = Some(text.into());
        Ok(target)
    }
}
