use super::{Agent, AgentBuilder, Arc, Limits, Tool};

impl Agent {
    /// Inspect this agent's validated settings. Changes through a copied builder leave this agent untouched.
    pub fn definition(&self) -> &crate::AgentDefinition {
        &self.definition
    }

    /// Derive an independent agent with the same defaults, tool order and shared tool implementations.
    pub fn to_builder(&self) -> AgentBuilder {
        let tools = self
            .definition
            .tools
            .iter()
            .filter_map(|schema| self.tools.get(&schema.name).cloned())
            .collect();
        AgentBuilder {
            runtime_code: false,
            sources: self.sources.to_vec(),
            selection: super::runtime_agent::Selection::Explicit,
            instruction_override: None,
            hooks: self.hooks.to_vec(),
            sections: self.sections.to_vec(),
            binding: self.binding.clone(),
            programs: self.programs.to_vec(),
            definition: self.definition.as_ref().clone(),
            tools,
        }
    }
}

impl AgentBuilder {
    /// Request the runtime's code mode executor. Off by default. A managed program
    /// registered on this builder overrides the runtime's default.
    pub fn use_runtime_code_mode(mut self) -> Self {
        self.runtime_code = true;
        self
    }
    pub(super) fn bind_tools(&mut self, provider: Option<&crate::code_mode::AgentProgram>) -> Result<(), crate::Error> {
        crate::core::code_mode::ProgramPolicy::bind_default(self.runtime_code, &mut self.programs, provider, |p| {
            &p.policy
        })?;
        self.capture_tools();
        Ok(())
    }

    /// Set the sampling temperature. Left to the provider by default.
    pub fn temperature(mut self, value: f64) -> Self {
        self.definition.sampling.temperature = Some(value);
        self
    }

    /// Set the nucleus sampling probability. Left to the provider by default.
    pub fn top_p(mut self, value: f64) -> Self {
        self.definition.sampling.top_p = Some(value);
        self
    }

    /// Replace the stop sequences. Left to the provider by default.
    pub fn stop(mut self, values: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.definition.sampling.stop = Some(values.into_iter().map(Into::into).collect());
        self
    }

    /// Set the final answer format. No constraint by default.
    pub fn output_format(mut self, format: crate::OutputFormat) -> Self {
        self.definition.output_format = Some(format);
        self
    }

    /// Add provider-executed tools such as web search. Empty by default.
    pub fn native_tools(mut self, tools: impl Into<Arc<[crate::NativeTool]>>) -> Self {
        self.definition.native_tools = tools.into();
        self
    }

    /// Restrict model tool selection. By default let the provider decide.
    pub fn tool_choice(mut self, choice: crate::ToolChoice) -> Self {
        self.definition.tool_choice = Some(choice);
        self
    }

    /// Select the provider and model for this agent.
    pub fn model(mut self, provider: impl Into<String>, model: impl Into<String>) -> Self {
        self.selection = super::runtime_agent::Selection::Explicit;
        self.definition.provider = provider.into();
        self.definition.model = model.into();
        self
    }

    /// Set a nonempty, unique list of input modalities. By default the adapter describes the model.
    /// This list is kept across model switches. Strict preflight still checks the selected provider.
    pub fn input_modalities(mut self, items: impl Into<Arc<[crate::InputModality]>>) -> Self {
        self.definition.input_modalities = Some(items.into());
        self
    }

    /// Set the application instructions.
    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instruction_override = Some(instructions.into());
        self
    }

    pub(super) fn capture_outputs(&mut self) {
        self.definition.tool_outputs = self
            .tools
            .iter()
            .zip(self.definition.tools.iter())
            .filter_map(|(tool, schema)| tool.output_schema().map(|output| (schema.name.clone(), output)))
            .collect();
    }

    /// Set the identifier of a derived agent. By default a copy keeps its original identity.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.definition.id = id.into();
        self
    }

    /// Set the display name. The default for a new definition is its initial identifier.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.definition.name = Some(name.into());
        self
    }

    /// Describe the agent for other participants. No description by default.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.definition.description = Some(description.into());
        self
    }
}

impl AgentBuilder {
    /// Replace all application tools, including on a copied builder. By default copies inherit them.
    /// An empty list clears the tools. Use tool to append a tool of a different type.
    pub fn tools(mut self, tools: impl IntoIterator<Item = impl Tool + 'static>) -> Self {
        self.tools.clear();
        self.definition.tool_sources.clear();
        tools.into_iter().fold(self, Self::tool)
    }

    /// Replace code mode programs on a copy. By default copies keep their original grants.
    pub fn programs(mut self, programs: impl IntoIterator<Item = crate::code_mode::AgentProgram>) -> Self {
        self.programs = programs.into_iter().collect();
        self
    }

    /// Override the tool call budget. A copied agent inherits its original budget by default.
    pub fn max_tool_calls(mut self, calls: u32) -> Self {
        self.definition.limits.tool_calls = Some(calls);
        self
    }

    /// Register a tool in model catalog order.
    pub fn tool(mut self, tool: impl Tool + 'static) -> Self {
        self.tools.push(Arc::new(tool));
        self
    }

    /// Assign a source to existing tools, for use with program source selectors.
    /// Ungrouped by default. Later assignments replace earlier ones for the same tool.
    pub fn tool_source(
        mut self,
        source: impl Into<String>,
        tools: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let source = source.into();
        self.definition
            .tool_sources
            .extend(tools.into_iter().map(|name| (name.into(), source.clone())));
        self
    }

    /// Set all default limits.
    pub fn limits(mut self, limits: Limits) -> Self {
        self.definition.limits = limits;
        self
    }

    /// Set the work step budget.
    pub fn max_steps(mut self, steps: u32) -> Self {
        self.definition.limits.steps = Some(steps);
        self
    }

    /// Enable pinned task memory with custom limits and initial notes. Each
    /// new session starts with its own copy. The default configuration has no seeds.
    pub fn memory_config(mut self, settings: crate::AgentMemoryConfig) -> Self {
        self.definition.memory_config = Some(settings);
        self.memory(true)
    }

    /// Enable or disable task memory.
    pub fn memory(mut self, enabled: bool) -> Self {
        self.definition.memory = Some(enabled);
        self
    }

    /// Register an exclusive program after application tools. No programs are installed by default.
    pub fn program(mut self, program: crate::code_mode::AgentProgram) -> Self {
        self.programs.push(program);
        self
    }
}

impl super::SessionBuilder {
    /// Register an explicit program for just this session. Other sessions inherit only the agent grants.
    pub fn program(mut self, program: crate::code_mode::AgentProgram) -> Result<Self, crate::Error> {
        let definition = self
            .agent
            .definition
            .as_ref()
            .clone()
            .with_program(program.policy.clone())?;
        self.agent.definition = Arc::new(definition);
        let mut registrations = self.agent.programs.to_vec();
        registrations.push(program);
        self.agent.programs = registrations.into();
        Ok(self)
    }

    /// Restrict code mode for this session. Inherits the agent grant by default.
    pub fn code_mode(mut self, scope: crate::code_mode::ProgramScope) -> Self {
        self.options.program_scope = Some(scope);
        self
    }
}
