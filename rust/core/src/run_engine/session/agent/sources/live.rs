//! A source supplies one immutable revision per invocation. Registry edits can also refresh dispatch between calls.
use super::{Definition, Error, RequestTemplate, Tool, Tools, Update};
use crate::run_engine::{
    Completion, EffectId, FailureDiagnostic,
    agent::{Packet, Receipts, Session, registry::ToolCatalog},
    model_catalog,
    session::{SourceReference, SourceSnapshot},
};
use std::sync::Arc;

/// Captured tools from one synchronous source callback. The caller supplies an opaque, nonempty revision.
pub struct ToolCatalogSnapshot {
    /// Revision pinned for every model step in this invocation.
    pub revision: String,
    /// Tool implementations in declaration order. Empty by default.
    pub tools: Vec<Arc<dyn Tool>>,
}

impl ToolCatalogSnapshot {
    /// Capture an empty revision.
    pub fn new(revision: impl Into<String>) -> Self {
        Self {
            revision: revision.into(),
            tools: Vec::new(),
        }
    }

    /// Append one implementation.
    pub fn tool(mut self, tool: impl Tool + 'static) -> Self {
        self.tools.push(Arc::new(tool));
        self
    }
}

#[derive(Clone)]
pub(in crate::run_engine::session::agent) struct Binding {
    registry: Option<ToolCatalog>,
    sources: bool,
    current: Option<Generation>,
}

#[derive(Clone)]
struct Generation {
    pinned: ToolCatalog,
    base: Arc<Definition>,
    handles: Arc<Tools>,
}

impl Binding {
    fn changed(&self) -> bool {
        self.current
            .as_ref()
            .zip(self.registry.as_ref())
            .is_some_and(|(current, registry)| registry.changed(&current.pinned))
    }
}

impl RequestTemplate {
    /// Enable tool capture for this template. No callbacks or live tools unless configured.
    pub fn with_catalog(mut self, registry: Option<ToolCatalog>, sources: bool) -> Self {
        if sources || registry.is_some() {
            self.binding = Some(Box::new(Binding {
                registry,
                sources,
                current: None,
            }));
        }
        self
    }

    pub(in crate::run_engine::session::agent) fn plan_catalog(&self, start: &mut crate::run_engine::session::Start) {
        if let Some(port) = &self.binding {
            start.prepare_tool_sources = port.sources;
            start.capture_request_catalog =
                port.registry.is_some() || (port.sources && !self.definition.programs.is_empty());
        }
    }

    /// Invoke sources in declaration order and admit the entire batch before publishing a revision.
    pub fn prepare_sources(
        &mut self,
        id: EffectId,
        handles: (&Arc<Tools>, &mut Option<Arc<Tools>>),
        snapshots: impl Iterator<Item = Result<super::ToolSourceSnapshot, Error>>,
    ) -> Completion {
        match self.admit_snapshots(handles, snapshots) {
            Ok(snapshot) => Completion::ToolSourcesPrepared { id, snapshot },
            Err(error) => failure(id, error),
        }
    }

    fn admit_snapshots(
        &mut self,
        (base, bound): (&Arc<Tools>, &mut Option<Arc<Tools>>),
        snapshots: impl Iterator<Item = Result<super::ToolSourceSnapshot, Error>>,
    ) -> Result<SourceSnapshot, Error> {
        let mut update = Update {
            definition: (*self.definition).clone(),
            tools: self.definition.tools.to_vec(),
            handles: (**base).clone(),
        };
        let mut references = Vec::new();
        for result in snapshots {
            let source = result?;
            if update
                .definition
                .source_revisions
                .iter()
                .any(|(id, _)| id == &source.id)
            {
                return Err(Error::config(super::CONFLICT));
            }
            references.push(SourceReference {
                source_id: source.id.clone(),
                revision: source.revision.clone(),
            });
            update.install(source)?;
        }
        let tools = update
            .tools
            .iter()
            .skip(self.definition.tools.len())
            .map(|t| t.register(update.definition.budget(t)))
            .collect();
        update.definition.tools = update.tools.into();
        self.project_catalog(update.definition)?;
        let request_limit = self.request_limit()?;
        *bound = Some(Arc::new(update.handles));
        Ok(SourceSnapshot {
            tools,
            references,
            request_limit,
        })
    }

    fn project_catalog(&mut self, definition: Definition) -> Result<(), Error> {
        definition.validate()?;
        definition.check_programs()?;
        self.tools = definition.model_tools()?;
        self.definition = Arc::new(definition);
        Ok(())
    }

    /// Materialize exactly the generation selected for the request or pending dispatch.
    pub fn capture_catalog(
        &mut self,
        id: EffectId,
        base: &Arc<Tools>,
        bound: &mut Option<Arc<Tools>>,
    ) -> Result<Completion, Error> {
        self.refresh(base, bound)?;
        let definition = &self.definition;
        let tools = definition
            .tools
            .iter()
            .map(|t| t.register(definition.budget(t)))
            .collect();
        let program_facts = if definition.programs.is_empty() {
            None
        } else {
            Some(definition.program_facts(&definition.advertised()?))
        };
        let snapshot = model_catalog::Snapshot {
            tools,
            program_facts,
            request_limit: self.request_limit()?,
            paired: false,
            program_request_width: None,
            advertised: None,
            catalog_ref: None,
        };
        Ok(Completion::ModelCatalogCaptured { id, snapshot })
    }

    fn refresh(&mut self, base: &Arc<Tools>, bound: &mut Option<Arc<Tools>>) -> Result<(), Error> {
        let Some(binding) = self.binding.as_mut() else {
            return Ok(());
        };
        let Some(live) = &binding.registry else { return Ok(()) };
        if binding.current.is_some() && !binding.changed() {
            return Ok(());
        }
        let pinned = live.for_request();
        let generation = binding.current.get_or_insert_with(|| Generation {
            pinned: pinned.clone(),
            base: self.definition.clone(),
            handles: bound.as_ref().unwrap_or(base).clone(),
        });
        generation.pinned = pinned;
        let mut definition = (*generation.base).clone();
        let mut handles = (*generation.handles).clone();
        let mut schemas = definition.tools.to_vec();
        for (schema, tool) in generation.pinned.entries() {
            let name = schema.name.clone();
            if let Some(output) = tool.output_schema() {
                definition.tool_outputs.insert(name.clone(), output);
            }
            definition.tool_budgets.insert(name.clone(), tool.budget());
            handles.insert(name, tool);
            schemas.push(schema);
        }
        definition.tools = schemas.into();
        self.project_catalog(definition)?;
        *bound = Some(Arc::new(handles));
        Ok(())
    }
}

impl Session {
    /// Resume with the live registry version observed after these effects. Pinned sources do not refresh.
    pub fn resume_request(&mut self, receipts: Receipts, template: &RequestTemplate) -> Result<Packet, Error> {
        if template.binding.as_deref().is_some_and(Binding::changed)
            && let Some(active) = self.state.active.as_mut()
        {
            active.run.refresh.changed();
        }
        self.resume(receipts)
    }
}

fn failure(id: EffectId, error: Error) -> Completion {
    let (code, message) = match error {
        Error::Tool { code, message } => (code, message),
        other => ("TOOL_SOURCE_SNAPSHOT_INVALID".into(), other.to_string()),
    };
    let diagnostic = Some(FailureDiagnostic::new("ToolSourceError", message, Some(code)));
    Completion::Failure {
        id,
        error: 0,
        diagnostic,
        call_id: None,
        aborted: false,
        skills: false,
    }
}
