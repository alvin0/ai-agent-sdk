//! Dynamic model context and tool touches.
use super::{SessionBuilder, work::Pending};
pub use crate::core::run_engine::agent::context::{
    ContextSectionScope, ContextSectionState, ContextToolTouch, ResolveContext,
};
use crate::{Error, core::run_engine::agent::context::ContextCall};
use std::{pin::Pin, sync::Arc};

type Task = Pin<Box<dyn Future<Output = Result<Option<ContextSectionState>, Error>> + Send>>;
type Resolver = Arc<dyn Fn(ResolveContext) -> Task + Send + Sync>;

/// A named, recomputed block of model context. Resolves before each model step.
#[derive(Clone)]
pub struct ContextSection {
    id: String,
    retraction_text: Option<String>,
    resolve: Resolver,
}

impl ContextSection {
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

impl SessionBuilder {
    /// Mount one section, after any already registered. Section ids must be unique.
    pub fn context_section(mut self, section: ContextSection) -> Self {
        Arc::make_mut(&mut self.agent.definition).register_context(section.id, section.retraction_text);
        self.handlers.sections.push(section.resolve);
        self
    }
}

#[derive(Default)]
pub(super) struct Sections(Vec<Resolver>);

impl Sections {
    fn push(&mut self, resolve: Resolver) {
        self.0.push(resolve);
    }
    pub(super) fn dispatch(&self, call: ContextCall) -> Result<Pending, Error> {
        let resolve = usize::try_from(call.section)
            .ok()
            .and_then(|index| self.0.get(index))
            .cloned()
            .ok_or_else(|| Error::config("Unregistered context section"))?;
        Ok(Pending::Callback(Box::pin(call.resolve(move |input| resolve(input)))))
    }
}
