//! Resolve the application-supplied team port against the actual worker and role.
use super::{Definition, Error, Member, Team, TeamObserver, WorkerTeamTools};
use crate::run_engine::{
    agent::{Tool, ToolSchema, controls::AgentMode},
    session::{commands::CallerTool, team_sessions::coordinator::Coordinator},
};
use crate::team::{
    managed_catalog::{Schema, Surface},
    worker_launch::{Delivery, Projection, Prompt},
};
use std::{collections::HashMap, sync::Arc};

type Tools = HashMap<String, Arc<dyn Tool>>;

pub(super) struct Override {
    prompt: String,
    controls: Vec<CallerTool>,
    tools: Tools,
}

impl TeamObserver {
    /// Resolve the live observer. A worker falls back to the session listener when none was supplied.
    pub fn receiver<T>(self, lead: Option<T>, worker: Option<T>, session: Option<T>) -> Option<T> {
        match self {
            Self::Caller => None,
            Self::Agent => lead,
            Self::Worker => {
                let Ok(route) = Delivery::resolve::<std::convert::Infallible>(worker.is_some(), || {
                    Ok(Delivery::fallback(true, session.is_some()))
                });
                match route {
                    Delivery::Forward => worker,
                    Delivery::Session => session,
                    Delivery::Direct => None,
                }
            }
        }
    }
}

impl Coordinator {
    fn enabled(&self, member: Member) -> bool {
        !matches!(self.member_tool_access(member.0), WorkerTeamTools::Disabled)
    }
    fn restricted(&self, member: Member) -> bool {
        self.member_role(member.0).is_some_and(|role| role.restricted())
    }
}

impl Team {
    /// Replace the legacy worker's team instructions and controls. Application tools keep their own catalog.
    pub fn worker_surface(&mut self, prompt: String, tools: Vec<Arc<dyn Tool>>) -> Result<(), Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or_else(|| Error::host("missing team"))?;
        if !matches!(owner.model_tool_surface, Surface::Legacy) {
            return Err(Error::config("worker_surface requires ModelToolSurface::Legacy"));
        }
        let mut bindings = HashMap::new();
        let mut controls = Vec::new();
        for tool in tools {
            let ToolSchema {
                name,
                description,
                parameters,
                ..
            } = tool.schema();
            if bindings.insert(name.clone(), tool).is_some() {
                return Err(Error::config(format!("a tool named \"{name}\" is already registered")));
            }
            controls.push(CallerTool {
                schema: Schema {
                    name,
                    description,
                    parameters,
                },
                hosted: true,
            });
        }
        self.replacement = Some(Box::new(Override {
            prompt,
            controls,
            tools: bindings,
        }));
        Ok(())
    }

    /// Bind replaced controls to the worker's implementations, or use its original tools without copying.
    pub fn implementations(&mut self, member: Member, tools: &Tools) -> Result<Option<Arc<Tools>>, Error> {
        let Some(caller) = &self.replacement else {
            return Ok(None);
        };
        let state = &mut self.state.0;
        let owner = state.managed.as_mut().ok_or_else(|| Error::host("missing team"))?;
        if member == Member::lead() || !owner.enabled(member) {
            return Ok(None);
        }
        let session = state
            .sessions
            .get_mut(&member.0)
            .ok_or_else(|| Error::host("missing member"))?;
        owner.install_caller_tools(member.0, session, &caller.controls)?;
        let mut bindings = tools.clone();
        for (name, tool) in &caller.tools {
            bindings.insert(name.clone(), tool.clone());
        }
        Ok(Some(Arc::new(bindings)))
    }

    pub(super) fn project(
        &self,
        member: Member,
        definition: &mut Definition,
        tools: Vec<ToolSchema>,
    ) -> Result<(), Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or_else(|| Error::host("missing team"))?;
        let entry = self
            .entries
            .get(&member.0)
            .ok_or_else(|| Error::host("member no longer attached"))?;
        let caller = self.replacement.as_ref().filter(|_| member != Member::lead());
        let prompt = Prompt::resolve::<Error>(
            caller.map(|port| port.prompt.as_str()),
            || Ok(entry.instructions.as_str()),
            || Ok(Some(!owner.restricted(member))),
        )?;
        if !prompt.skills {
            definition.native_tools = Arc::default();
        }
        if !prompt.instructions.is_empty() {
            if !definition.instructions.is_empty() {
                definition.instructions.push_str("\n\n");
            }
            definition.instructions.push_str(prompt.instructions);
        }
        let session = self.state.session(member.0)?;
        let restricted = owner.restricted(member);
        definition
            .programs
            .retain_mut(|program| program.for_worker(restricted, &session.tool_catalog));
        let projection = Projection::resolve::<Error>(
            member != Member::lead(),
            || Ok(definition.mode == AgentMode::Basic),
            || Ok(!definition.programs.is_empty()),
        )?;
        let granted = |tool: &ToolSchema| session.tool_catalog.contains_key(tool.name.as_str());
        if matches!(projection, Projection::Callable) && tools.is_empty() && definition.tools.iter().all(granted) {
            return Ok(());
        }
        let mut catalog = definition
            .tools
            .iter()
            .filter(|tool| granted(tool))
            .cloned()
            .collect::<Vec<_>>();
        catalog.extend(tools);
        if restricted {
            crate::team::worker_launch::append_provider(
                &mut catalog,
                definition.programs.first().map(|p| p.name()),
                |tool, name| Ok::<_, Error>(tool.name == name),
            )?;
        }
        definition.tools = catalog.into();
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct TurnProjection {
    pub(super) programs: Option<crate::run_engine::program::Config>,
    pub(super) request_limit: Option<crate::run_engine::model_request_limit::Limit>,
}

impl Team {
    pub(super) fn turn_projection(&self, member: Member, base: Option<&Definition>) -> Result<TurnProjection, Error> {
        let Some(base) = base else {
            return Ok(TurnProjection::default());
        };
        let programs = if base.programs.is_empty() {
            None
        } else {
            let mut definition = base.clone();
            self.project(member, &mut definition, Vec::new())?;
            definition.program_config()?
        };

        let request_limit = if base.limits.model_request_bytes.is_some() {
            let tools = self
                .state
                .0
                .managed
                .iter()
                .flat_map(|owner| owner.model_tools(member.0))
                .map(ToolSchema::from)
                .collect();
            self.template(member, base, tools)?.request_limit()?
        } else {
            None
        };
        Ok(TurnProjection {
            programs,
            request_limit,
        })
    }
}
