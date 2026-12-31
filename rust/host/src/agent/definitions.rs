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
            programs: self.programs.to_vec(),
            definition: self.definition.as_ref().clone(),
            tools,
        }
    }
}

impl AgentBuilder {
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
    /// Register a tool in model catalog order.
    pub fn tool(mut self, tool: impl Tool + 'static) -> Self {
        self.tools.push(Arc::new(tool));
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
