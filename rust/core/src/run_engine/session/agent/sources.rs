//! Replace a source between turns. Prepare the request, scheduler and child grants together.
use super::{Definition, Error, RequestTemplate, Session, Tool, ToolSchema};
use crate::{
    composition::{
        string_is_bounded,
        tool_source::{CONFLICT, CatalogBudget, INVALID, MAX_SOURCES},
    },
    run_engine::AgentRun,
};
use std::{collections::HashMap, sync::Arc};

/// Read a synchronous tool snapshot unless cancellation already won. A callback error is public only by code.
pub fn acquire_snapshot<T>(cancel: &super::Cancel, read: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    use crate::composition::tool_source::SnapshotFailure;
    let stopped = || cancel.reason().is_some();
    SnapshotFailure::before(stopped())
        .and_then(|()| read().map_err(|_| SnapshotFailure::callback(stopped())))
        .map_err(|failure| Error::Tool {
            code: failure.code().into(),
            message: failure.message().into(),
        })
}

mod live;
pub use crate::composition::tool_source::{TOOL_SOURCE_API_VERSION, TOOL_SOURCE_KIND};
pub(super) use live::Binding;
pub use live::ToolCatalogSnapshot;

/// Check the source name before accepting a snapshot callback.
pub fn validate_source_id(name: &str) -> Result<(), Error> {
    if !string_is_bounded(name, 256) {
        return Err(Error::Tool {
            code: "TOOL_SOURCE_SNAPSHOT_INVALID".into(),
            message: "Tool source definition is invalid".into(),
        });
    }
    Ok(())
}

/// Check the agent and session sources together before invoking any callbacks.
pub fn validate_source_names<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> Result<(), Error> {
    if names.len() > MAX_SOURCES {
        return Err(Error::config(INVALID));
    }
    crate::composition::tool_source::source_names(names.map(Some)).map_err(|_| Error::Tool {
        code: "TOOL_SOURCE_ID_CONFLICT".into(),
        message: CONFLICT.into(),
    })
}

mod team;
pub use team::TeamCatalog;

type Tools = HashMap<String, Arc<dyn Tool>>;

/// A snapshot captured by the application. Replacing a source replaces all of its old bindings.
pub struct ToolSourceSnapshot {
    id: String,
    revision: String,
    tools: Vec<Arc<dyn Tool>>,
}

impl ToolSourceSnapshot {
    /// Start with no tools. Both identifiers must be nonempty and at most 256 bytes.
    pub fn new(id: impl Into<String>, revision: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            revision: revision.into(),
            tools: Vec::new(),
        }
    }

    /// Append a callable tool in catalog order. Names must be distinct across sources and local tools.
    pub fn tool(mut self, tool: impl Tool + 'static) -> Self {
        self.tools.push(Arc::new(tool));
        self
    }

    /// Append existing shared tool handles, preserving their order.
    pub fn tools(mut self, tools: impl IntoIterator<Item = Arc<dyn Tool>>) -> Self {
        self.tools.extend(tools);
        self
    }
}

/// A live catalog change. Removal of an unknown source is a no-op.
pub enum SourceChange<'a> {
    /// Register a new source or replace the entire snapshot of an existing one.
    Register(ToolSourceSnapshot),
    /// Withdraw the tools and grants of the given source.
    Remove(&'a str),
}

struct Update {
    definition: Definition,
    tools: Vec<ToolSchema>,
    handles: Tools,
}

fn declaration(tool: &ToolSchema) -> Result<serde_json::Value, Error> {
    let mut value = serde_json::to_value(tool).map_err(|_| Error::config(INVALID))?;
    if let Some(timeout) = tool.timeout
        && let Some(fields) = value.as_object_mut()
    {
        fields.insert("timeoutMs".into(), serde_json::json!(timeout.as_millis()));
    }
    Ok(value)
}

impl Update {
    fn remove(&mut self, id: &str) {
        self.definition.source_revisions.retain(|(key, _)| key != id);
        self.tools.retain(|tool| {
            let name = &tool.name;
            if self.definition.tool_sources.get(name).is_none_or(|source| source != id) {
                return true;
            }
            self.handles.remove(name);
            self.definition.tool_sources.remove(name);
            self.definition.tool_outputs.remove(name);
            self.definition.tool_budgets.remove(name);
            false
        });
    }

    fn register(&mut self, id: &str, revision: String) -> Result<usize, Error> {
        let revisions = &self.definition.source_revisions;
        if let Some(index) = revisions.iter().position(|(key, _)| key == id) {
            // Even an empty snapshot keeps its place ahead of all later sources.
            let offset = self
                .tools
                .iter()
                .position(|tool| {
                    self.definition
                        .tool_sources
                        .get(&tool.name)
                        .is_some_and(|source| revisions.iter().skip(index).any(|(key, _)| key == source))
                })
                .unwrap_or(self.tools.len());
            self.remove(id);
            self.definition
                .source_revisions
                .insert(index, (id.to_owned(), revision));
            return Ok(offset);
        }
        if self.definition.tool_sources.values().any(|name| name == id) {
            return Err(Error::config(CONFLICT));
        }
        if revisions.len() >= MAX_SOURCES {
            return Err(Error::config(INVALID));
        }
        self.definition.source_revisions.push((id.to_owned(), revision));
        Ok(self.tools.len())
    }

    fn install(&mut self, snapshot: ToolSourceSnapshot) -> Result<(), Error> {
        let ToolSourceSnapshot { id, revision, tools } = snapshot;
        if !string_is_bounded(&id, 256) || !string_is_bounded(&revision, 256) {
            return Err(Error::config(INVALID));
        }
        let start = self.register(&id, revision)?;
        for (offset, tool) in tools.into_iter().enumerate() {
            let schema = tool.schema();
            let name = schema.name.clone();
            if self.tools.iter().any(|t| t.name == name) {
                return Err(Error::Tool {
                    code: crate::agent_definition::capabilities::TOOL_CONFLICT.into(),
                    message: CONFLICT.into(),
                });
            }
            self.definition.tool_sources.insert(name.clone(), id.clone());
            if let Some(output) = tool.output_schema() {
                self.definition.tool_outputs.insert(name.clone(), output);
            }
            self.definition.tool_budgets.insert(name.clone(), tool.budget());
            self.tools.insert(start.saturating_add(offset), schema);
            self.handles.insert(name, tool);
        }
        self.check_size()
    }

    fn check_size(&self) -> Result<(), Error> {
        let mut budget = CatalogBudget::default();
        let invalid = || Error::config(INVALID);
        for (id, _) in &self.definition.source_revisions {
            let group: Vec<_> = self
                .tools
                .iter()
                .filter(|tool| self.definition.tool_sources.get(&tool.name) == Some(id))
                .collect();
            budget.admit(
                group.len(),
                || {
                    let values = group.into_iter().map(declaration).collect::<Result<Vec<_>, Error>>()?;
                    let bytes = serde_json::to_vec(&values).map_err(|_| invalid())?;
                    u64::try_from(bytes.len()).map_err(|_| invalid())
                },
                invalid,
            )?;
        }
        Ok(())
    }
}

impl SourceChange<'_> {
    fn prepare(self, definition: &Definition, handles: &Tools) -> Result<Option<Update>, Error> {
        if let Self::Remove(id) = &self
            && !definition.source_revisions.iter().any(|(key, _)| key == *id)
        {
            return Ok(None);
        }
        let mut update = Update {
            definition: definition.clone(),
            tools: definition.tools.to_vec(),
            handles: handles.clone(),
        };
        match self {
            Self::Register(snapshot) => update.install(snapshot)?,
            Self::Remove(id) => update.remove(id),
        }
        update.definition.tools = std::mem::take(&mut update.tools).into();
        update.definition.validate()?;
        update.definition.check_programs()?;
        Ok(Some(update))
    }

    /// Update a session builder before resolving its provider and grants. No changes on failure.
    pub fn configure(self, definition: &mut Arc<Definition>, tools: &mut Arc<Tools>) -> Result<(), Error> {
        if let Some(update) = self.prepare(definition, tools)? {
            *definition = Arc::new(update.definition);
            *tools = Arc::new(update.handles);
        }
        Ok(())
    }
}

impl Session {
    /// Replace the active catalog between turns. A rejected change preserves the previous revision.
    pub fn update_source(
        &mut self,
        change: SourceChange<'_>,
        template: &mut RequestTemplate,
        tools: &mut Arc<Tools>,
    ) -> Result<bool, Error> {
        self.check_open()?;
        if self.state.active.is_some() {
            return Err(Error::config("cannot change tool sources during an active turn"));
        }
        let Some(update) = change.prepare(&template.definition, tools)? else {
            return Ok(false);
        };
        self.install_catalog(update.definition, template)?;
        *tools = Arc::new(update.handles);
        Ok(true)
    }

    fn install_catalog(&mut self, definition: Definition, template: &mut RequestTemplate) -> Result<(), Error> {
        let registrations = definition
            .tools
            .iter()
            .map(|tool| tool.register(definition.budget(tool)))
            .collect();
        let catalog = AgentRun::catalog(registrations, (definition.mode, definition.can_ask()))
            .map_err(|error| Error::config(error.to_string()))?;
        let visible = definition.model_tools()?;
        self.programs = definition.program_config()?.map(Box::new);
        self.state.tool_catalog = catalog;
        template.definition = Arc::new(definition);
        template.tools = visible;
        Ok(())
    }
}
