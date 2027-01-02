//! Dynamic model context and tool touches.
use super::{AgentBuilder, Definition, SessionBuilder, work::Pending};
pub use crate::core::agent_definition::context_constants::{
    CONTEXT_SECTION_ID_PATTERN, CONTEXT_SECTION_INVALID, MAX_CONTEXT_SECTION_TEXT_BYTES,
};
use crate::core::run_engine::agent::context::ContextRegistration;
pub use crate::core::run_engine::agent::context::{
    ContextSectionScope, ContextSectionState, ContextToolTouch, ResolveContext,
};
use crate::{Error, core::run_engine::agent::context::ContextCall};
use std::{pin::Pin, sync::Arc};

type Task = Pin<Box<dyn Future<Output = Result<Option<ContextSectionState>, Error>> + Send>>;
pub(super) type Resolver = Arc<dyn Fn(ResolveContext) -> Task + Send + Sync>;

/// A named, recomputed block of model context. Resolves before each model step.
#[derive(Clone)]
pub struct ContextSection {
    id: String,
    retraction_text: Option<String>,
    resolve: Resolver,
}

impl ContextSection {
    /// Configured retraction notice. None uses the default notice.
    pub fn retraction(&self) -> Option<&str> {
        self.retraction_text.as_deref()
    }

    /// Id used to replace the matching definition resolver for one session.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Resolve just this section. With no result the section retracts its previous content.
    pub async fn resolve(&self, context: ResolveContext) -> Result<Option<ContextSectionState>, Error> {
        (self.resolve)(context).await
    }

    /// Resolve a section in registration order. None retracts the last visible state.
    /// An error leaves the prior text available to the model.
    pub fn new<F>(id: impl Into<String>, resolve: impl Fn(ResolveContext) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Result<Option<ContextSectionState>, Error>> + Send + 'static,
    {
        Self {
            id: id.into(),
            retraction_text: None,
            resolve: Arc::new(move |input| Box::pin(resolve(input))),
        }
    }

    /// Override the SDK's default notice when the section stops applying.
    pub fn retraction_text(mut self, text: impl Into<String>) -> Self {
        self.retraction_text = Some(text.into());
        self
    }
}

impl AgentBuilder {
    /// Append a default section. Initially empty. A session may replace it by id.
    pub fn context_section(mut self, section: ContextSection) -> Self {
        self.definition.register_context(section.id, section.retraction_text);
        self.sections.push(section.resolve);
        self
    }

    /// Replace all default sections, including inherited resolvers on a copied definition.
    pub fn context_sections(mut self, sections: impl IntoIterator<Item = ContextSection>) -> Self {
        self.definition.context_sections.clear();
        self.sections.clear();
        sections.into_iter().fold(self, Self::context_section)
    }
}

impl SessionBuilder {
    /// Mount one section, after any already registered. Section ids must be unique.
    pub fn context_section(mut self, section: ContextSection) -> Self {
        self.handlers.sections.overrides.push((
            ContextRegistration::new(section.id, section.retraction_text),
            section.resolve,
        ));
        self
    }
}

#[derive(Default)]
pub(super) struct Sections {
    overrides: Vec<(ContextRegistration, Resolver)>,
    bound: Vec<Resolver>,
}

impl Sections {
    pub(super) fn bind(&mut self, definition: &mut Definition, base: &[Resolver]) -> Result<(), Error> {
        self.bound = definition.bind_context(base, std::mem::take(&mut self.overrides))?;
        Ok(())
    }
    pub(super) fn dispatch(&self, call: ContextCall) -> Result<Pending, Error> {
        let resolve = usize::try_from(call.section)
            .ok()
            .and_then(|index| self.bound.get(index))
            .cloned()
            .ok_or_else(|| Error::config("Unregistered context section"))?;
        Ok(Pending::Callback(Box::pin(call.resolve(move |input| resolve(input)))))
    }
}
