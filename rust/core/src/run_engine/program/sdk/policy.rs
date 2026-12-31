//! Agent-scoped grants are checked against the same catalog as program tools on the wire.
use super::{CodeModeError, CodeModeLimits, Result, config};
use crate::run_engine::{
    agent::{Definition, ToolSchema},
    program::{
        catalog::Config,
        exposure::{Exposure, Grant, Selector, ToolFacts},
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

/// A program tool definition. The allow list starts empty and never inherits unrelated tools.
#[derive(Clone, Debug)]
pub struct ProgramPolicy {
    name: String,
    allow: Vec<String>,
    maximum: u16,
    limits: CodeModeLimits,
    pub(super) prelude: Option<String>,
}

impl ProgramPolicy {
    /// Capture named children. Limits must be valid and the call allowance must be 1 through 1,000.
    pub fn new(
        allow: impl IntoIterator<Item = impl Into<String>>,
        maximum: u16,
        limits: CodeModeLimits,
        prelude: Option<String>,
    ) -> Result<Self> {
        limits.check()?;
        let policy = Self {
            name: crate::code_mode::DEFAULT_TOOL_NAME.into(),
            allow: allow.into_iter().map(Into::into).collect(),
            maximum,
            limits,
            prelude,
        };
        Exposure::compile(vec![policy.grant()], &[]).map_err(|_| config())?;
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
        let surface = crate::code_mode::program::surface(false);
        let description = surface.get("description").and_then(Value::as_str).unwrap_or_default();
        ToolSchema {
            name: self.name.clone(),
            description: description.to_owned(),
            parameters: json!({"type":"object","required":["code"],"additionalProperties":false,
                "properties":{"code":{"type":"string","description":surface.get("body")}}}),
            timeout: None,
        }
    }

    /// Check the source before a host can start its executor.
    pub fn source(&self, value: Value) -> Result<String> {
        let code = value
            .get("code")
            .and_then(Value::as_str)
            .ok_or_else(|| CodeModeError::new("INVALID_ARGUMENTS", "code must be a string"))?;
        self.limits.admit(code)?;
        Ok(code.to_owned())
    }

    fn grant(&self) -> Grant {
        Grant {
            tool: self.name.clone(),
            allow: self.allow.iter().cloned().map(|name| Selector::Tool { name }).collect(),
            max_calls: self.maximum,
            code_only: false,
            inherited_hidden: None,
            constraints: Vec::new(),
        }
    }
}

impl Definition {
    pub(in crate::run_engine) fn program_config(
        &self,
    ) -> std::result::Result<Option<Config>, crate::run_engine::agent::Error> {
        if self.programs.is_empty() {
            return Ok(None);
        }
        let facts = self
            .advertised()?
            .iter()
            .filter(|tool| tool.name != crate::run_engine::deep::SUBMIT)
            .map(|tool| ToolFacts {
                name: tool.name.clone(),
                source: None,
                generated: tool.name == crate::run_engine::deep::clarification::ASK,
                generation: 0,
                context: false,
                description: tool.description.clone(),
                parameters: Arc::new(tool.parameters.clone()),
                output_schema: None,
            })
            .collect();
        let native = self
            .native_tools
            .iter()
            .map(|tool| tool.name().name().to_owned())
            .collect();
        let grants = self.programs.iter().map(ProgramPolicy::grant).collect();
        Ok(Some(Config::fixed(grants, native, facts)))
    }
}
