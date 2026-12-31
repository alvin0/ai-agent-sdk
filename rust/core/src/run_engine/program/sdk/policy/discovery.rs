//! Declarations and prompt sections from the exact catalog granted to an invocation.
use super::{Definition, Error, Exposure, ProgramPolicy, ToolFacts, Value, access};
use crate::run_engine::program::{
    catalog,
    context::{Input, Section},
    sdk::ProgramTool,
};

fn descriptors(exposure: &Exposure, facts: &[ToolFacts], name: &str) -> Result<Vec<ProgramTool>, Error> {
    let granted = exposure
        .grants(name, facts)
        .ok_or_else(|| Error::config(format!("Unknown program tool {name}")))?;
    match catalog::context_input(granted) {
        Input::Absent => Ok(Vec::new()),
        Input::Render { tools } => Ok(tools.into_iter().map(ProgramTool).collect()),
        Input::TooLarge { size } => Err(Error::Tool {
            code: "PROGRAM_GRANT_TOO_LARGE".into(),
            message: access::too_large(size).ok_or_else(|| Error::host("invalid program grant size"))?,
        }),
    }
}

impl Definition {
    /// Resolve one program's catalog using the same grant as its executor. No tools are implicitly added.
    pub fn program_descriptors(&self, name: &str) -> Result<Vec<ProgramTool>, Error> {
        let grants = self.programs.iter().map(|p| p.grant(&self.tools)).collect();
        let exposure = Exposure::compile(grants, &[]).map_err(|_| Error::config("Invalid program grant"))?;
        descriptors(&exposure, &self.program_facts(&self.advertised()?), name)
    }
}

impl ProgramPolicy {
    pub(super) fn section(&self, exposure: &Exposure, facts: &[ToolFacts]) -> Result<Section, Error> {
        let text = if self.types {
            Some(self.render(exposure, facts)?)
        } else {
            None
        };
        Ok(Section {
            name: self.name.clone(),
            text,
        })
    }

    fn render(&self, exposure: &Exposure, facts: &[ToolFacts]) -> Result<String, Error> {
        let tools = match descriptors(exposure, facts, self.name()) {
            Ok(tools) => tools,
            Err(Error::Tool { code, message }) => return Ok(format!("{code}: {message}")),
            Err(error) => return Err(error),
        };
        let declarations = crate::code_mode::render_code_mode_types(&tools, self.style, None)
            .map_err(|error| Error::config(error.message))?;
        let surface = self.surface();
        let prefix = surface.get("context").and_then(Value::as_str).unwrap_or_default();
        Ok(format!("{prefix}{declarations}"))
    }
}
