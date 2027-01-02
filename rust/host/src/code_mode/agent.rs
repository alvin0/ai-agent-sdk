//! Host-owned executor. Selection, validation, usage and output belong to the program capability.
use super::{
    CodeModeBuilder, CodeModeError, CodeModeExecutor, ProgramExposure, ProgramInvocation, ProgramOutput,
    ProgramSelector,
};
use crate::core::code_mode::Fusion;
use crate::core::code_mode::{ChildPort, ProgramPolicy, ProgramStart};
use crate::{ActionFusionStep, Error, PreparedTool, Tool, ToolContext, ToolMode, ToolReview, ToolSchema};
use serde_json::Value;
use std::{pin::Pin, sync::Arc};

pub(crate) type Result<T> = std::result::Result<T, CodeModeError>;
type Output<'a> = Pin<Box<dyn Future<Output = Result<ProgramOutput>> + Send + 'a>>;

type Close<'a> = Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;
trait Execute: Send + Sync {
    fn shutdown(&self) -> Close<'_>;
    fn start<'a>(
        &'a self,
        start: ProgramStart,
        policy: (&'a ProgramPolicy, ProgramInvocation),
        port: &'a mut dyn ChildPort,
    ) -> Output<'a>;
}

impl<E: CodeModeExecutor> Execute for E {
    fn shutdown(&self) -> Close<'_> {
        Box::pin(self.close())
    }
    fn start<'a>(
        &'a self,
        start: ProgramStart,
        policy: (&'a ProgramPolicy, ProgramInvocation),
        port: &'a mut dyn ChildPort,
    ) -> Output<'a> {
        Box::pin(start.execute(self, policy, port))
    }
}

/// An exclusive code-mode tool that executes inside the active agent turn.
/// Each session resolves its own grants and applies the caller's approvals, hooks and tool budget.
#[derive(Clone)]
pub struct AgentProgram {
    pub(crate) policy: ProgramPolicy,
    executor: Executor,
    provider: Option<Arc<str>>,
}

impl<E: CodeModeExecutor + 'static> CodeModeBuilder<E> {
    /// Use this executor for code mode. All eligible agent tools are code-only by default.
    /// Narrow the selection with AgentProgram::allow, or disable it per session.
    pub fn code_mode(self) -> Result<AgentProgram> {
        let mut program = self.for_agent(std::iter::empty::<String>())?;
        program.policy = program.policy.code_mode();
        Ok(program)
    }

    /// Configure the MCP-facing program named code. By default it returns only the submitted result.
    pub fn for_mcp(self, names: impl IntoIterator<Item = impl Into<String>>) -> Result<AgentProgram> {
        let mut program = self.for_agent(names)?;
        program.policy = program.policy.mcp();
        Ok(program)
    }

    /// Grant named agent tools, including request_user_input when enabled.
    /// No other tools are granted. Standalone grants cannot be mixed into this form.
    pub fn for_agent(self, names: impl IntoIterator<Item = impl Into<String>>) -> Result<AgentProgram> {
        if !self.tools.is_empty() {
            return Err(CodeModeError::new(
                "INVALID_GRANT",
                "use named agent tools or standalone grants",
            ));
        }
        let policy =
            ProgramPolicy::new(names, self.maximum, self.limits, self.prelude)?.call_style(self.executor.call_style());
        let id = self.executor.id();
        crate::core::tool::grant::access::ProviderField::Id
            .check(!id.is_empty())
            .map_err(|message| CodeModeError::new("INVALID_GRANT", message))?;
        Ok(AgentProgram {
            provider: Some(Arc::from(id)),
            policy,
            executor: Executor::Code(Arc::new(self.executor)),
        })
    }
}

#[derive(Clone)]
enum Executor {
    Code(Arc<dyn Execute>),
    Actions(Arc<Fusion>),
}

pub(crate) enum Invocation {
    Code(ProgramInvocation),
    Actions(Value, ToolContext),
}

impl Invocation {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Code(input) => &input.call_id,
            Self::Actions(_, context) => &context.call_id,
        }
    }
}

impl AgentProgram {
    /// Diagnostic provider identifier. Action fusion has no code executor.
    pub fn id(&self) -> Option<&str> {
        self.provider.as_deref()
    }
    /// Forward an explicit close to the shared executor. Sessions never own its lifetime.
    pub async fn close(&self) -> Result<()> {
        match &self.executor {
            Executor::Code(executor) => executor.shutdown().await,
            Executor::Actions(_) => Ok(()),
        }
    }

    /// Set the model-facing tool name. Defaults to run_code.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.policy = self.policy.named(name);
        self
    }

    /// Replace the standard code tool description.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.policy = self.policy.description(description);
        self
    }

    /// Include declarations for granted tools in the prompt. Enabled by default.
    pub fn types(mut self, enabled: bool) -> Self {
        self.policy = self.policy.types(enabled);
        self
    }

    /// Describe synchronous calls for a direct executor. The default style uses await.
    pub fn call_style(mut self, style: super::CallStyle) -> Self {
        self.policy = self.policy.call_style(style);
        self
    }

    /// Select named tools or catalog sources. This replaces the original selection.
    pub fn allow(mut self, entries: impl IntoIterator<Item = impl Into<ProgramSelector>>) -> Self {
        self.policy = self.policy.allow(entries);
        self
    }

    /// Configure model visibility. Defaults to code-only for code mode and both for explicit grants.
    pub fn exposure(mut self, exposure: ProgramExposure) -> Self {
        self.policy = self.policy.exposure(exposure);
        self
    }

    pub(crate) fn bind(executors: Arc<[Self]>, policies: &[ProgramPolicy]) -> Arc<[Self]> {
        if executors.is_empty() {
            return executors;
        }
        policies
            .iter()
            .filter_map(|policy| {
                let program = executors.iter().find(|entry| entry.policy.name() == policy.name())?;
                Some(Self {
                    policy: policy.clone(),
                    executor: program.executor.clone(),
                    provider: program.provider.clone(),
                })
            })
            .collect()
    }

    pub(crate) fn prepare(&self, review: &ToolReview) -> Result<Invocation> {
        let context = &review.context;
        if matches!(&self.executor, Executor::Actions(_)) {
            return Ok(Invocation::Actions(review.args.clone(), context.clone()));
        }
        let source = self.policy.source(review.args.clone())?;
        let mut input = ProgramInvocation::new(&context.call_id, source, context.cancel.clone());
        input.turn = context.turn;
        input.step = context.step;
        Ok(Invocation::Code(input))
    }

    pub(crate) async fn run(&self, start: ProgramStart, input: Invocation, port: &mut dyn ChildPort) -> Result<Value> {
        match (&self.executor, input) {
            (Executor::Code(executor), Invocation::Code(input)) => {
                let output = executor.start(start, (&self.policy, input), port).await?;
                self.policy.publish(output).map_err(CodeModeError::from)
            }
            (Executor::Actions(fusion), Invocation::Actions(args, context)) => {
                fusion.invoke(start, (args, context.cancel), port).await
            }
            _ => Err(CodeModeError::new(
                "INVALID_GRANT",
                "program and invocation do not match",
            )),
        }
    }
}

/// An exclusive sequence of 1 to 64 child tool calls. Use [Self::grant] to install it with its permissions.
#[derive(Clone)]
pub struct ActionFusion(Arc<Fusion>);
impl ActionFusion {
    /// Declare a program with one mapping per child. The initial grant contains only those children.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: Value,
        steps: impl IntoIterator<Item = ActionFusionStep>,
    ) -> Result<Self> {
        let schema = ToolSchema {
            name: name.into(),
            description: description.into(),
            parameters,
            timeout: None,
        };
        Ok(Self(Arc::new(Fusion::new(schema, steps)?)))
    }
    /// Child names in first occurrence order. Repeated steps share one permission.
    pub fn allowed_tools(&self) -> impl Iterator<Item = &str> {
        self.0.policy().allowed_tools()
    }

    /// Number of child calls granted to the fusion, one per declared step.
    pub fn max_calls(&self) -> u16 {
        self.0.policy().max_calls()
    }

    /// Install with [crate::AgentBuilder::program]. All steps use the active session's budget and policies.
    pub fn grant(&self) -> AgentProgram {
        AgentProgram {
            policy: self.0.policy().clone(),
            provider: None,
            executor: Executor::Actions(self.0.clone()),
        }
    }
}

impl Tool for ActionFusion {
    fn schema(&self) -> ToolSchema {
        self.0.policy().schema()
    }

    fn prepare(&self, _: Value, _: ToolContext) -> std::result::Result<PreparedTool, Error> {
        let error = self.0.unmounted();
        Ok(PreparedTool::new(ToolMode::Exclusive, async move { Err(error) }))
    }
}
