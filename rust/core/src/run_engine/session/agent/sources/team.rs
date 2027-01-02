//! Pin the application team's visible tools for the duration of a session turn.
use super::{Arc, Definition, Error, RequestTemplate, Session, Tool, Tools};

/// A full, ordered session catalog, retained across the team's invocation projections.
pub struct TeamCatalog {
    definition: Arc<Definition>,
    handles: Arc<Tools>,
}

impl TeamCatalog {
    /// Capture the unfiltered catalog once after session creation.
    pub fn new(template: &RequestTemplate, handles: &Arc<Tools>) -> Self {
        Self {
            definition: template.definition.clone(),
            handles: handles.clone(),
        }
    }

    /// Apply an application filter only when the session has a catalog.
    pub fn needs_filter(&self) -> bool {
        let Ok(enabled) =
            super::super::options::creation::project_team_catalog(!self.definition.tools.is_empty(), || {
                Ok::<_, std::convert::Infallible>(true)
            });
        enabled
    }

    /// Expose application tools in declaration order. Engine-owned capabilities stay private.
    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.definition
            .tools
            .iter()
            .filter_map(|s| self.handles.get(&s.name).cloned())
            .collect()
    }

    fn project(&self, tools: Vec<Arc<dyn Tool>>) -> Result<(Definition, Tools), Error> {
        let mut definition = (*self.definition).clone();
        let mut handles = Tools::new();
        let mut ordered = Vec::new();
        for tool in tools {
            let schema = tool.schema();
            let name = schema.name.clone();
            definition.tool_outputs.remove(&name);
            if let Some(output) = tool.output_schema() {
                definition.tool_outputs.insert(name.clone(), output);
            }
            ordered.push((schema, tool.budget()));
            handles.insert(name, tool);
        }
        for schema in self.definition.tools.iter() {
            if !self.handles.contains_key(&schema.name) {
                ordered.push((schema.clone(), self.definition.budget(schema)));
            }
        }
        definition.catalog(ordered.into_iter());
        definition.validate()?;
        definition.check_programs()?;
        Ok((definition, handles))
    }

    /// Bind one complete projection to both model requests and dispatch. Never change a running call.
    pub fn bind(
        &self,
        session: &mut Session,
        target: (&mut RequestTemplate, &mut Arc<Tools>),
        (instructions, tools): (String, Vec<Arc<dyn Tool>>),
    ) -> Result<(), Error> {
        session.check_open()?;
        let (mut definition, handles) = self.project(tools)?;
        if !instructions.is_empty() {
            definition.instructions.push_str("\n\n");
            definition.instructions.push_str(&instructions);
        }
        let system = RequestTemplate::system_for(&definition, target.0.overlay.as_deref())?;
        session.install_catalog(definition, target.0)?;
        target.0.replace_system(system);
        *target.1 = Arc::new(handles);
        Ok(())
    }
}
