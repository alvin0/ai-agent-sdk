//! A standalone host reuses the agent scheduler and the invocation's effect driver.
use super::{Resources, Run};
use crate::{
    Error, Event, SessionBuilder, ToolResult, UserInput,
    code_mode::{ProgramInvocation, ProgramTool},
    core::run_engine::agent::{self, Definition},
};
use crate::{PreparedTool, Tool, ToolContext, ToolMode, ToolSchema, core::code_mode::McpProgram};
use std::sync::Arc;

/// An immutable grant and tool catalog with a fresh result store per call.
/// Rebuild the host to use a different tool snapshot. No model provider is required.
#[derive(Clone)]
pub struct ProgramHost {
    definition: Arc<Definition>,
    resources: Arc<Resources>,
}

impl SessionBuilder {
    /// Capture this session's tools, interceptors, approval broker and checkpoint handler.
    /// Calls run without a model, without a backing transcript and without automatic compaction.
    pub fn program_host(self) -> Result<ProgramHost, Error> {
        let prepared = self.prepare_for(false)?;
        Ok(ProgramHost {
            definition: prepared.definition,
            resources: Arc::new(prepared.resources),
        })
    }
}

impl ProgramHost {
    /// Discover the resolved grant of one named program. Excludes unavailable and top-level tools.
    pub fn descriptors(&self, name: &str) -> Result<Vec<ProgramTool>, Error> {
        self.definition.program_descriptors(name)
    }

    /// Schedule a single program. Report its public tool result, including a refused or failed call.
    /// Dropping this future cancels the pending invocation and its outstanding child.
    pub async fn run(&self, name: &str, invocation: ProgramInvocation) -> Result<Arc<ToolResult>, Error> {
        let id = invocation.call_id.clone();
        let mut state = agent::Session::open(&self.definition, self.resources.clock.now())?;
        let mut run = Run::bind(&mut state, &self.resources, None, true).with_cancel(invocation.signal.clone());
        let input = run.prepare_input(UserInput::Text(String::new()))?;
        run.signals.check()?;
        let packet = run.state.start_program(input, name, invocation)?;
        run.accept(packet);
        let mut parent = None;
        while let Some(event) = run.next().await {
            if let Event::ToolResult { id: call, result } = event?
                && call == id
            {
                parent = Some(result);
            }
        }
        run.finish().await?;
        parent.ok_or_else(|| Error::host("no result for standalone program"))
    }
}

struct McpTool {
    registration: McpProgram,
    host: ProgramHost,
}

impl ProgramHost {
    /// Export an MCP program as a single tool for McpHandler. It exposes no child tools to the peer.
    /// The default registration name for CodeModeBuilder::for_mcp is code.
    pub fn mcp_tool(&self, name: &str) -> Result<impl Tool + 'static, Error> {
        let registration = self.definition.mcp_program(name)?;
        Ok(McpTool {
            registration,
            host: self.clone(),
        })
    }
}

impl Tool for McpTool {
    fn schema(&self) -> ToolSchema {
        self.registration.schema().clone()
    }

    fn prepare(&self, args: serde_json::Value, context: ToolContext) -> Result<PreparedTool, Error> {
        let call = self.registration.invocation(args, context)?;
        let host = self.host.clone();
        let name = self.registration.schema().name.clone();
        Ok(PreparedTool::new(ToolMode::Exclusive, async move {
            McpProgram::result(host.run(&name, call).await)
        }))
    }
}
