//! The current request configuration and synchronous inspection of the bound catalog.
use super::{Error, RequestTemplate, Session, ToolSchema};

impl RequestTemplate {
    /// Effective model effort. A model change discards the source model's setting.
    pub fn reasoning_effort(&self) -> Option<String> {
        crate::run_engine::call_config::generation(&self.definition, self.requested_tokens, self.target.is_none()).1
    }

    /// Agent context window in tokens. None leaves it to the selected model.
    pub fn context_window(&self) -> Option<u32> {
        self.definition.context_window
    }

    /// Input kinds allowed by the agent. Omission selects the adapter's modalities.
    pub fn input_modalities(&self) -> Option<&[super::InputModality]> {
        self.definition.input_modalities.as_deref()
    }

    /// Effective local tool schemas for this request, in declaration order.
    pub fn tools(&self) -> &[ToolSchema] {
        &self.tools
    }

    /// Native schemas are advertised after local tools and run on the provider.
    pub fn native_tools(&self) -> &[super::NativeTool] {
        &self.definition.native_tools
    }
}

impl Session {
    /// Render the current skill summaries and optional additional instructions before the mode suffix.
    /// No provider lookup is started by this inspection.
    pub fn system_instructions(&self, template: &RequestTemplate, additional: Option<&str>) -> Result<String, Error> {
        let base = &template.definition.instructions;
        let mut system = match self.skills.as_deref() {
            None => base.clone(),
            Some(state) => state.render(base)?,
        };
        super::JsonSession::append_overlay(&mut system, additional);
        Ok(system)
    }
}
