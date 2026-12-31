//! Two-phase tool port. Preparing a call validates arguments without starting its body.
use super::{Cancel, Error, ToolSchema};
use crate::run_engine::protocol::{ToolFailure, ToolSettlementOutcome};
use crate::run_engine::tool_result::rendering::{body_outcome, settlement};
use crate::run_engine::{
    Completion, EffectId, SlotId, ToolCall, ToolMode, ToolOutcome, ToolPreparation, ToolSettlement,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

/// A structured application log sink. Fields belong to one log entry.
pub type ToolLogger =
    Arc<dyn Fn(crate::observability::pipeline::sdk::LogLevel, &str, &serde_json::Map<String, Value>) + Send + Sync>;

/// Identity and cancellation supplied to a tool invocation.
#[derive(Clone)]
#[non_exhaustive]
pub struct ToolContext {
    /// Session log sink shared with program children. No sink by default.
    pub logger: Option<ToolLogger>,
    /// Model-supplied call ID.
    pub call_id: String,
    /// Turn number within this conversation.
    pub turn: u32,
    /// Model step within the turn.
    pub step: u32,
    /// Cancellation of the run.
    pub cancel: Cancel,
    /// Program that made this request. Absent on top-level tools.
    pub parent_call_id: Option<String>,
}

impl ToolContext {
    /// Identify an invocation outside a session. The caller supplies its one-based turn, step and cancellation scope.
    pub fn new(call_id: impl Into<String>, turn: u32, step: u32, cancel: Cancel) -> Self {
        Self {
            logger: None,
            call_id: call_id.into(),
            turn,
            step,
            cancel,
            parent_call_id: None,
        }
    }
}

/// Prepared work starts when the host first polls the body.
pub struct PreparedTool {
    /// Whether other calls may run concurrently.
    pub mode: ToolMode,
    /// The asynchronous operation.
    pub body: Pin<Box<dyn Future<Output = Result<Value, Error>> + Send>>,
}

impl PreparedTool {
    /// Serialize policies that can invalidate the tool's initial concurrency classification.
    pub fn classify_policy(&mut self, rewrites: bool) {
        if rewrites {
            self.mode = ToolMode::Exclusive;
        }
    }
    /// Defer execution until the engine issues a start effect.
    pub fn new(mode: ToolMode, body: impl Future<Output = Result<Value, Error>> + Send + 'static) -> Self {
        Self {
            mode,
            body: Box::pin(body),
        }
    }
}

/// An application tool. The schema is captured when building the agent.
/// Bodies are polled on the task driving the run. Use Tokio's spawn_blocking for blocking work.
/// Work spawned by the tool can outlive cancellation and needs its own shutdown mechanism.
pub trait Tool: Send + Sync {
    /// Declared JSON result schema, used when a nested program consumes this tool. No schema by default.
    fn output_schema(&self) -> Option<Arc<Value>> {
        None
    }

    /// Result and call-count limits. Default tools are charged and inherit the turn limit.
    fn budget(&self) -> super::ToolBudget {
        super::ToolBudget::default()
    }
    /// Return a stable description for the model.
    fn schema(&self) -> ToolSchema;
    /// Check arguments and return an unpolled body.
    fn prepare(&self, args: Value, context: ToolContext) -> Result<PreparedTool, Error>;
    /// Prepare a call whose arguments are subject to policy. After validation a true
    /// answer overrides any concurrency declaration. This defaults to ordinary preparation.
    fn prepare_with_policy(
        &self,
        args: Value,
        context: ToolContext,
        rewrites: &dyn Fn() -> bool,
    ) -> Result<PreparedTool, Error> {
        let mut work = self.prepare(args, context)?;
        work.classify_policy(rewrites());
        Ok(work)
    }
}

type Classifier = Box<dyn Fn(&Value) -> bool + Send + Sync>;
type Prepare = Box<dyn Fn(Value, ToolContext, Mode<'_>) -> Result<PreparedTool, Error> + Send + Sync>;

struct Mode<'a> {
    declared: ToolMode,
    classify: Option<&'a Classifier>,
    rewrites: Option<&'a dyn Fn() -> bool>,
}

fn invalid_arguments(error: serde_json::Error) -> Error {
    Error::Tool {
        code: "INVALID_ARGUMENTS".into(),
        message: format!("invalid arguments: {error}"),
    }
}

impl Mode<'_> {
    fn prepare<A: DeserializeOwned>(self, args: Value) -> Result<(A, ToolMode), Error> {
        let Some(check) = self.classify else {
            let parsed = serde_json::from_value(args).map_err(invalid_arguments)?;
            let mode = if self.rewrites.is_some_and(|check| check()) {
                ToolMode::Exclusive
            } else {
                self.declared
            };
            return Ok((parsed, mode));
        };
        let parsed = A::deserialize(&args).map_err(invalid_arguments)?;
        if self.rewrites.is_some_and(|check| check()) {
            return Ok((parsed, ToolMode::Exclusive));
        }
        let safe = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&args))).ok();
        Ok((parsed, crate::run_engine::execution::execution_mode_of(safe)))
    }
}

/// A closure-backed tool. Execution is exclusive unless explicitly opted in.
pub struct FunctionTool {
    output_schema: Option<Arc<Value>>,
    classify: Option<Classifier>,
    schema: ToolSchema,
    budget: super::ToolBudget,
    mode: ToolMode,
    prepare: Prepare,
}

/// Adapt a typed function to the tool port. Serde checks its arguments before execution.
pub fn tool<A, F, Fut, R>(
    name: impl Into<String>,
    description: impl Into<String>,
    parameters: Value,
    call: F,
) -> FunctionTool
where
    A: DeserializeOwned + Send + 'static,
    F: Fn(A, ToolContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<R, Error>> + Send + 'static,
    R: serde::Serialize,
{
    let call = Arc::new(call);
    FunctionTool {
        output_schema: None,
        schema: ToolSchema {
            name: name.into(),
            description: description.into(),
            parameters,
            timeout: None,
        },
        mode: ToolMode::Exclusive,
        classify: None,
        budget: Default::default(),
        prepare: Box::new(move |args, context, mode| {
            let (args, mode) = mode.prepare::<A>(args)?;
            let callback = call.clone();
            Ok(PreparedTool::new(mode, async move {
                let result = callback(args, context).await?;
                serde_json::to_value(result).map_err(|error| Error::tool(error.to_string()))
            }))
        }),
    }
}

impl FunctionTool {
    /// Advertise a JSON schema for structured child results. No output shape is assumed by default.
    pub fn output_schema(mut self, schema: Value) -> Self {
        self.output_schema = Some(Arc::new(schema));
        self
    }

    /// Limit the estimated tokens of a result. The turn limit applies if lower or this is unset.
    pub fn max_output_tokens(mut self, tokens: u32) -> Self {
        self.budget.max_output_tokens = Some(tokens);
        self
    }

    /// Allow calls to overlap other parallel calls.
    pub fn parallel(mut self) -> Self {
        self.classify = None;
        self.mode = ToolMode::Parallel;
        self
    }

    /// Allow a reporting-only call as a sibling of submit_result. Defaults to false.
    /// This does not change the number of calls charged to the run.
    pub fn completion_exempt(mut self, exempt: bool) -> Self {
        self.budget.completion_exempt = exempt;
        self
    }

    /// Decide whether this invocation may overlap other safe calls. Defaults to exclusive.
    /// This replaces an earlier classification, including a blanket parallel declaration.
    pub fn is_concurrency_safe(mut self, classify: impl Fn(&Value) -> bool + Send + Sync + 'static) -> Self {
        self.classify = Some(Box::new(classify));
        self
    }

    /// Configure a limit for the body of this tool.
    pub fn timeout(mut self, duration: Duration) -> Self {
        self.schema.timeout = Some(duration);
        self
    }
}

impl Tool for FunctionTool {
    fn output_schema(&self) -> Option<Arc<Value>> {
        self.output_schema.clone()
    }

    fn budget(&self) -> super::ToolBudget {
        self.budget
    }

    fn schema(&self) -> ToolSchema {
        self.schema.clone()
    }

    fn prepare(&self, args: Value, context: ToolContext) -> Result<PreparedTool, Error> {
        let mode = Mode {
            declared: self.mode,
            classify: self.classify.as_ref(),
            rewrites: None,
        };
        (self.prepare)(args, context, mode)
    }

    fn prepare_with_policy(
        &self,
        args: Value,
        context: ToolContext,
        rewrites: &dyn Fn() -> bool,
    ) -> Result<PreparedTool, Error> {
        let mode = Mode {
            declared: self.mode,
            classify: self.classify.as_ref(),
            rewrites: Some(rewrites),
        };
        (self.prepare)(args, context, mode)
    }
}

impl ToolCall {
    /// Provider-assigned call identifier.
    pub fn call_id(&self) -> &str {
        &self.call_id
    }

    /// Arguments as originally received, before preparation or rewriting.
    pub fn raw_arguments(&self) -> &str {
        &self.raw_arguments
    }

    /// Retain the original wire arguments for lifecycle hooks without copying the request.
    pub fn into_raw_arguments(self) -> String {
        self.raw_arguments
    }

    /// Registered tool name.
    pub fn name(&self) -> &str {
        &self.tool_name
    }

    /// Prepare the arguments of an engine call.
    pub fn prepare(&self, tool: &dyn Tool, position: (u32, u32), cancel: Cancel) -> Result<PreparedTool, Error> {
        let (args, context) = self.parsed(position, cancel)?;
        tool.prepare(args, context)
    }

    /// Parse a call once for both preparation and review.
    pub fn review(&self, position: (u32, u32), cancel: Cancel) -> Result<super::ToolReview, Error> {
        let (args, context) = self.parsed(position, cancel)?;
        Ok(super::ToolReview {
            args,
            context,
            tool_name: self.tool_name.clone(),
        })
    }

    fn parsed(&self, position: (u32, u32), cancel: Cancel) -> Result<(Value, ToolContext), Error> {
        let args = crate::run_engine::arguments::read(&self.raw_arguments).map_err(|e| Error::Tool {
            code: e.code,
            message: e.message,
        })?;
        Ok((
            args,
            ToolContext::new(self.call_id.clone(), position.0, position.1, cancel),
        ))
    }
}

impl From<Error> for crate::code_mode::CodeModeError {
    fn from(error: Error) -> Self {
        let record = failure(error);
        Self::new(record.code, record.message)
    }
}

fn failure(error: Error) -> ToolFailure {
    let (code, message) = match error {
        Error::Tool { code, message } | Error::FatalTool { code, message } => (code, message),
        other => (crate::tool::errors::TOOL_ERROR_CODES.failed.into(), other.to_string()),
    };
    ToolFailure {
        extra: None,
        message,
        code,
    }
}

impl crate::run_engine::ToolResult {
    /// Render a successful text result with the same defaults as a completed tool call.
    pub fn text(text: impl Into<String>) -> Result<Self, Error> {
        local_outcome(Ok(Value::String(text.into())))
            .project(false)
            .map_err(crate::run_engine::WireFault::Run)
            .map_err(Error::from)
    }
}

pub(in crate::run_engine) fn local_outcome(result: Result<Value, Error>) -> ToolOutcome {
    match result {
        Ok(value) => ToolOutcome {
            admitted: true,
            value: Some(value),
            ..ToolOutcome::default()
        },
        Err(error) => ToolOutcome {
            admitted: true,
            error: Some(failure(error)),
            ..ToolOutcome::default()
        },
    }
}

impl Completion {
    /// Receipt for a prepared or invalid call.
    pub fn prepared(id: EffectId, slot: SlotId, result: Result<ToolMode, Error>) -> Self {
        let preparation = match result {
            Ok(mode) => ToolPreparation::Ready {
                args: slot.into(),
                mode,
            },
            Err(error) => ToolPreparation::Failed { error: failure(error) },
        };
        Self::ToolPrepared { id, preparation }
    }

    /// Receipt for a direct exclusive call.
    pub fn executed(id: EffectId, result: Result<Value, Error>) -> Self {
        Self::Tool {
            id,
            result: Box::new(body_outcome(result)),
        }
    }
}

impl ToolSettlement {
    /// A scheduled call returned or its timer fired.
    pub fn settled(slot: SlotId, result: Option<Result<Value, Error>>) -> Self {
        let outcome = result.map_or(ToolSettlementOutcome::TimedOut, settlement);
        Self { slot, outcome }
    }
}

impl ToolOutcome {
    /// Whether the native tool body produced a successful result.
    pub(crate) fn observed_success(&self) -> bool {
        self.error.is_none() && !self.supplied.as_ref().is_some_and(|result| result.is_error())
    }
}

impl ToolSettlement {
    /// Identity and success of a native tool body without its return value.
    pub(crate) fn observed(&self) -> (SlotId, bool) {
        let ok = matches!(&self.outcome,ToolSettlementOutcome::Result {result} if result.observed_success());
        (self.slot, ok)
    }
}
