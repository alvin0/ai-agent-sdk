//! Agent-scoped grants are checked against the same catalog as program tools on the wire.
mod discovery;
mod provider;
use super::{CodeModeError, CodeModeLimits, ProgramExposure, ProgramScope, ProgramSelector};
use crate::run_engine::{
    agent::{Definition, Error, ToolChoice, ToolSchema},
    program::{
        catalog::Config,
        exposure::{Exposure, Grant, Selector, ToolFacts},
    },
};
use crate::{agent_mode::control_names, tool::grant::access};
use serde_json::{Value, json};
use std::sync::Arc;

/// A program tool definition. Explicit grants never inherit unrelated tools.
#[derive(Clone, Debug)]
pub struct ProgramPolicy {
    name: String,
    action: Option<Arc<ToolSchema>>,
    description: Option<String>,
    types: bool,
    pub(super) result_only: bool,
    pub(super) style: crate::code_mode::CallStyle,
    allow: Option<Vec<ProgramSelector>>,
    exposure: ProgramExposure,
    managed: bool,
    constraint: Option<Vec<ProgramSelector>>,
    hide_base: bool,
    maximum: u16,
    limits: CodeModeLimits,
    pub(super) prelude: Option<String>,
}

impl ProgramPolicy {
    pub(super) fn action(schema: ToolSchema, plan: super::fusion::Plan) -> super::Result<Self> {
        let maximum = u16::try_from(plan.maximum).map_err(|_| super::CodeModeError::internal())?;
        let mut policy = Self::new(plan.allow, maximum, CodeModeLimits::default(), None)?
            .named(schema.name.clone())
            .types(false);
        policy.action = Some(Arc::new(schema));
        Ok(policy)
    }

    /// Exact child names in grant order. Source-based permissions are resolved only at execution.
    pub fn allowed_tools(&self) -> impl Iterator<Item = &str> {
        self.allow.iter().flatten().filter_map(|entry| match entry {
            ProgramSelector::Tool(name) => Some(name.as_str()),
            ProgramSelector::Source(_) => None,
        })
    }

    /// Calls allowed per invocation. An action fusion gets one call per step by default.
    pub fn max_calls(&self) -> u16 {
        self.maximum
    }

    /// Capture named children. Limits must be valid and the call allowance must be 1 through 1,000.
    pub fn new(
        allow: impl IntoIterator<Item = impl Into<String>>,
        maximum: u16,
        limits: CodeModeLimits,
        prelude: Option<String>,
    ) -> super::Result<Self> {
        limits.check()?;
        let policy = Self {
            name: crate::code_mode::DEFAULT_TOOL_NAME.into(),
            action: None,
            description: None,
            types: true,
            result_only: false,
            style: crate::code_mode::CallStyle::default(),
            allow: Some(
                allow
                    .into_iter()
                    .map(|name| ProgramSelector::Tool(name.into()))
                    .collect(),
            ),
            exposure: ProgramExposure::Both,
            managed: false,
            constraint: None,
            hide_base: false,
            maximum,
            limits,
            prelude,
        };
        access::call_cap(Some(f64::from(maximum))).map_err(|_| super::config())?;
        Ok(policy)
    }

    /// Name in the model tool catalog. Defaults to run_code.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Limits shared by the host and executor.
    pub fn limits(&self) -> CodeModeLimits {
        self.limits
    }

    /// Capture the model-facing schema once when registering this program.
    pub fn schema(&self) -> ToolSchema {
        if let Some(schema) = &self.action {
            return schema.as_ref().clone();
        }
        let surface = self.surface();
        let description = surface.get("description").and_then(Value::as_str).unwrap_or_default();
        ToolSchema {
            name: self.name.clone(),
            description: self.description.clone().unwrap_or_else(|| description.to_owned()),
            parameters: json!({"type":"object","required":["code"],"additionalProperties":false,
                "properties":{"code":{"type":"string","description":surface.get("body")}}}),
            timeout: None,
        }
    }

    fn surface(&self) -> Value {
        crate::code_mode::program::surface(self.style == crate::code_mode::CallStyle::Direct)
    }

    /// Replace the description supplied by the executor's call style.
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// Include declarations in the prompt. Enabled by default.
    pub fn types(mut self, enabled: bool) -> Self {
        self.types = enabled;
        self
    }

    /// Select synchronous or asynchronous syntax in the description and declarations. Defaults to async.
    pub fn call_style(mut self, style: crate::code_mode::CallStyle) -> Self {
        self.style = style;
        self
    }

    /// Check the source before a host can start its executor.
    pub fn source(&self, value: Value) -> super::Result<String> {
        let code = value
            .get("code")
            .and_then(Value::as_str)
            .ok_or_else(|| CodeModeError::new("INVALID_ARGUMENTS", "code must be a string"))?;
        self.limits.admit(code)?;
        Ok(code.to_owned())
    }

    /// Select the session-managed code mode tool. It hides all eligible agent tools by default.
    pub fn code_mode(mut self) -> Self {
        self.managed = true;
        self.allow = None;
        self.exposure = ProgramExposure::default();
        self
    }

    /// Change the public name, which defaults to run_code.
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Explicitly select children, replacing the default catalog selection.
    pub fn allow(mut self, entries: impl IntoIterator<Item = impl Into<ProgramSelector>>) -> Self {
        self.allow = Some(entries.into_iter().map(Into::into).collect());
        self
    }

    /// Specify direct model visibility. Explicit program grants default to Both.
    pub fn exposure(mut self, exposure: ProgramExposure) -> Self {
        self.exposure = exposure;
        self
    }

    fn narrow(&mut self, mut scope: ProgramScope, tools: &[ToolSchema]) -> Result<(), Error> {
        use access::layers::{Bound, Layers};
        let restrict = scope.allow.is_some();
        let dynamic = self.allow.is_none() && !restrict;
        let allow = Bound::read(
            self.allow.take(),
            || Ok::<_, Error>(defaults(tools)),
            || Ok(scope.allow.take()),
        )?;
        let calls = Bound::new(self.maximum, scope.maximum);
        let layers = Layers::resolve(allow, calls, scope.exposure, || Ok::<_, Error>(self.exposure))?;
        access::call_cap(Some(f64::from(layers.calls.session))).map_err(Error::config)?;
        let outside = restrict
            && layers
                .children
                .session
                .iter()
                .any(|item| !item.narrows(&layers.children.agent));
        layers
            .check(outside, (|v| *v, |n| Some(f64::from(*n))), || {
                Ok::<_, Error>(self.exposure)
            })?
            .map_err(Error::config)?;
        self.limits = scope.limits(self.limits)?;
        let (selection, cap, exposure) = layers.select(restrict, None, self.exposure);
        if restrict {
            check(&selection.allow)?;
        }
        self.maximum = cap;
        self.hide_base = selection.inherited_hidden.is_some();
        self.exposure = exposure;
        self.allow = (!dynamic).then_some(selection.allow);
        self.constraint = selection.constraints.into_iter().next();
        Ok(())
    }

    pub(in crate::run_engine) fn for_worker(
        &mut self,
        restricted: bool,
        tools: &crate::run_engine::ToolCatalog,
    ) -> bool {
        use crate::team::worker_launch::{inherited_program, role_children};
        if !tools.contains_key(&self.name) || !inherited_program(restricted, self.managed) {
            return false;
        }
        if restricted && let Some(children) = &mut self.allow {
            role_children(
                children,
                |child| match child {
                    ProgramSelector::Tool(name) => Some(name.as_str()),
                    ProgramSelector::Source(_) => None,
                },
                |name| tools.contains_key(name),
            );
        }
        true
    }

    fn grant(&self, tools: &[ToolSchema]) -> Grant {
        let allow = self.allow.as_ref().map_or_else(
            || defaults(tools).iter().map(Selector::from).collect(),
            |v| v.iter().map(Selector::from).collect(),
        );
        let scope: Option<Vec<_>> = self.constraint.as_ref().map(|v| v.iter().map(Selector::from).collect());
        Grant {
            tool: self.name.clone(),
            allow,
            max_calls: self.maximum,
            code_only: self.exposure.hides(),
            inherited_hidden: if self.hide_base { scope.clone() } else { None },
            constraints: scope.into_iter().collect(),
        }
    }
}

fn defaults(tools: &[ToolSchema]) -> Vec<ProgramSelector> {
    tools
        .iter()
        .filter(|tool| !control_names::is_mode_control(&tool.name))
        .map(|tool| ProgramSelector::Tool(tool.name.clone()))
        .collect()
}

fn check(entries: &[ProgramSelector]) -> Result<(), Error> {
    if entries.len() > usize::from(access::ALLOW_ENTRIES) {
        return Err(Error::config("Composition array exceeds its bound"));
    }
    entries.iter().try_for_each(ProgramSelector::admit)
}

impl Definition {
    /// Add an explicit tool grant to one session. This cannot activate a code mode provider.
    pub fn with_program(mut self, program: ProgramPolicy) -> Result<Self, Error> {
        access::enabled(false, program.managed.then_some(true)).map_err(Error::config)?;
        let mut tools = self.tools.to_vec();
        tools.push(program.schema());
        self.tools = tools.into();
        self.programs.push(program);
        self.check_programs()?;
        Ok(self)
    }

    /// Validate program registrations against the host catalog. No registrations by default.
    pub fn check_programs(&self) -> Result<(), Error> {
        if self.programs.is_empty() {
            return Ok(());
        }
        let graph = self.programs.iter().map(|program| {
            let literals = program.allow.iter().flatten().filter_map(|selector| match selector {
                ProgramSelector::Tool(name) => Some(name.as_str()),
                ProgramSelector::Source(_) => None,
            });
            (program.name(), literals, program.maximum)
        });
        crate::tool::grant::snapshot::check_graph(graph).map_err(Error::config)?;
        for program in &self.programs {
            let name = program.name();
            let reserved = control_names::is_mode_control(name);
            access::check_name(!name.is_empty(), reserved).map_err(|fault| match fault {
                access::NameFault::Invalid(text) => Error::config(text),
                access::NameFault::Reserved(text) => Error::config(format!("{text}{name}")),
            })?;
            let taken = self.tools.iter().filter(|tool| tool.name == name).count() > 1;
            access::reserve(taken).map_err(|prefix| Error::config(format!("{prefix}{name}")))?;
            if let Some(allow) = program.allow.as_ref() {
                check(allow)?;
                self.check_program_children(allow)?;
            }
        }
        Ok(())
    }

    fn check_program_children(&self, allow: &[ProgramSelector]) -> Result<(), Error> {
        for item in allow {
            if let ProgramSelector::Tool(name) = item {
                let native = self.native_tools.iter().any(|t| t.name().name() == name);
                access::check_native(native)
                    .map_err(|(prefix, suffix)| Error::config(format!("{prefix}{name}{suffix}")))?;
            }
        }
        Ok(())
    }

    pub(in crate::run_engine) fn resolve_programs(&mut self, scope: Option<ProgramScope>) -> Result<(), Error> {
        let registered = self.programs.iter_mut().find(|p| p.managed);
        let enabled =
            access::enabled(registered.is_some(), scope.as_ref().map(|s| !s.disabled)).map_err(Error::config)?;
        let Some(program) = registered else { return Ok(()) };
        if enabled {
            program.narrow(scope.unwrap_or_default(), &self.tools)?;
        } else {
            self.tools = self.tools.iter().filter(|t| t.name != program.name).cloned().collect();
            self.programs.retain(|p| !p.managed);
        }
        Ok(())
    }

    pub(in crate::run_engine) fn program_facts(&self, tools: &[ToolSchema]) -> Arc<[ToolFacts]> {
        tools
            .iter()
            .filter(|tool| tool.name != crate::run_engine::deep::SUBMIT)
            .map(|tool| ToolFacts {
                name: tool.name.clone(),
                source: self.tool_sources.get(&tool.name).cloned(),
                generated: tool.name == crate::run_engine::deep::clarification::ASK,
                generation: 0,
                context: false,
                description: tool.description.clone(),
                parameters: Arc::new(tool.parameters.clone()),
                output_schema: self.tool_outputs.get(&tool.name).cloned(),
            })
            .collect()
    }

    pub(in crate::run_engine) fn model_tools(&self) -> Result<Arc<[ToolSchema]>, Error> {
        let tools = self.advertised()?;
        if self.programs.iter().all(|p| p.exposure == ProgramExposure::Both) {
            return Ok(tools);
        }
        let grants = self.programs.iter().map(|p| p.grant(&self.tools)).collect();
        let exposure = Exposure::compile(grants, &[]).map_err(|_| Error::config("Invalid program grant"))?;
        let hidden = |name: &str| {
            exposure.hidden_at(
                name,
                self.tool_sources.get(name).map(String::as_str),
                control_names::is_mode_control(name),
            )
        };
        if let Some(ToolChoice::Tool(name)) = &self.tool_choice {
            Exposure::check_choice(name, hidden(name)).map_err(|e| Error::config(e.to_string()))?;
        }
        Ok(tools.iter().filter(|t| !hidden(&t.name)).cloned().collect())
    }

    pub(in crate::run_engine) fn program_config(&self) -> Result<Option<Config>, Error> {
        if self.programs.is_empty() {
            return Ok(None);
        }
        let facts = self.program_facts(&self.advertised()?);
        let native: Vec<_> = self
            .native_tools
            .iter()
            .map(|tool| tool.name().name().to_owned())
            .collect();
        let grants: Vec<_> = self.programs.iter().map(|p| p.grant(&self.tools)).collect();
        let exposure =
            Exposure::compile(grants.clone(), &native).map_err(|_| Error::config("Invalid program grant"))?;
        let sections = self
            .programs
            .iter()
            .map(|program| program.section(&exposure, &facts))
            .collect::<Result<_, _>>()?;
        Ok(Some(Config::fixed(grants, native, facts, sections)))
    }
}
