use super::{Agent, AgentBuilder};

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
