//! Derive discovery, dispatch and public results from the registered program policy.
use super::ProgramPolicy;
use crate::{
    code_mode::{ProgramInvocation, ProgramOutput, mcp},
    run_engine::{
        ToolResult,
        agent::{Definition, Error, ToolContext, ToolSchema},
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

/// One MCP tool whose schema and execution refer to the same catalog generation.
#[derive(Clone)]
pub struct McpProgram {
    policy: ProgramPolicy,
    schema: ToolSchema,
}

impl Definition {
    /// Resolve an MCP-specific registration. Ordinary program registrations are not exported.
    pub fn mcp_program(&self, name: &str) -> Result<McpProgram, Error> {
        let policy = self
            .programs
            .iter()
            .find(|policy| policy.name() == name && policy.result_only)
            .ok_or_else(|| Error::config(format!("Unknown MCP program {name}")))?;
        let schema = mcp::schema(policy.schema(), policy.style, self.program_descriptors(name))?;
        Ok(McpProgram {
            policy: policy.clone(),
            schema,
        })
    }
}

impl ProgramPolicy {
    /// Use the default MCP name and omit internal logs and child accounting from the public result.
    pub fn mcp(mut self) -> Self {
        self.result_only = true;
        self.named(mcp::NAME)
    }

    /// Project the checked executor output according to the public surface of this registration.
    /// Agent calls include child usage and log data by default.
    pub fn publish(&self, output: ProgramOutput) -> Result<Value, Error> {
        if self.result_only {
            Ok(json!({"result":output.result}))
        } else {
            serde_json::to_value(output).map_err(|error| Error::host(error.to_string()))
        }
    }
}

impl McpProgram {
    /// Discovery metadata with the grant's declarations within the MCP byte budget.
    pub fn schema(&self) -> &ToolSchema {
        &self.schema
    }

    /// Validate the submitted source and inherit the outer call's position and cancellation.
    pub fn invocation(&self, args: Value, context: ToolContext) -> Result<ProgramInvocation, Error> {
        let code = self.policy.source(args).map_err(|error| Error::Tool {
            code: error.code,
            message: error.message,
        })?;
        Ok(ProgramInvocation {
            call_id: context.call_id,
            turn: context.turn,
            step: context.step,
            signal: context.cancel,
            code,
        })
    }

    /// Preserve public tool failures. A transport failure never exposes host details to the peer.
    pub fn result(output: Result<Arc<ToolResult>, Error>) -> Result<Value, Error> {
        let result = output.map_err(|_| Error::tool(mcp::PRIVATE_FAILURE))?;
        if let Some((code, message)) = result.failure() {
            return Err(Error::Tool {
                code: code.into(),
                message: message.into(),
            });
        }
        result.value().cloned().ok_or_else(|| Error::tool(mcp::PRIVATE_FAILURE))
    }
}
