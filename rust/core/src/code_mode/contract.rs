//! Limits and publications for an application-supplied isolated executor.
use crate::run_engine::agent::Cancel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Execution ceilings. Defaults match the TypeScript executor contract.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CodeModeLimits {
    /// Executor wall time, excluding human approval waits. Defaults to 60,000 ms.
    pub wall_ms: u32,
    /// Guest CPU time, 5,000 ms by default.
    pub cpu_ms: u32,
    /// Guest heap size. Defaults to 16 MiB.
    pub memory_bytes: u64,
    /// Maximum UTF-8 source length. Defaults to 32 KiB.
    pub max_source_bytes: u64,
    /// Log payload size, 16 KiB by default.
    pub max_log_bytes: u64,
    /// JSON result length, 16 KiB by default.
    pub max_result_bytes: u64,
}
impl Default for CodeModeLimits {
    fn default() -> Self {
        let [
            (_, wall_ms),
            (_, cpu_ms),
            (_, memory),
            (_, source),
            (_, logs),
            (_, result),
        ] = super::default_limits::DEFAULT_LIMITS;
        Self {
            wall_ms,
            cpu_ms,
            memory_bytes: memory.into(),
            max_source_bytes: source.into(),
            max_log_bytes: logs.into(),
            max_result_bytes: result.into(),
        }
    }
}

/// A program supplied by a model, including the identity of its parent call.
pub struct ProgramInvocation {
    /// Model-issued call id.
    pub call_id: String,
    /// Guest source, passed verbatim.
    pub code: String,
    /// Cooperative cancellation of this invocation and its children.
    pub signal: Cancel,
    /// Turn number. Defaults to one.
    pub turn: u32,
    /// Step number. Defaults to one.
    pub step: u32,
}
impl ProgramInvocation {
    /// Prepare a program for the first model step.
    pub fn new(call_id: impl Into<String>, code: impl Into<String>, signal: Cancel) -> Self {
        Self {
            call_id: call_id.into(),
            code: code.into(),
            signal,
            turn: 1,
            step: 1,
        }
    }
}

/// A public error suitable for returning to the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeModeError {
    /// Stable error code.
    pub code: String,
    /// Public message without stack traces.
    pub message: String,
}
impl CodeModeError {
    /// Create an executor failure. Keep implementation details out of the message.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
    /// Cancellation reported by an executor. The outer program and later bridge calls report a closed port.
    pub fn aborted() -> Self {
        Self::new("TOOL_ABORTED", super::cancelled().message)
    }
    /// A program tool is visible but the session did not grant it a nested tool port.
    /// The executor must not start without the port.
    pub fn require_port<T>(port: Option<T>) -> Result<T, Self> {
        port.ok_or_else(|| Self::new("PROGRAM_NOT_GRANTED", "code execution is not enabled for this session"))
    }
    pub(crate) fn internal() -> Self {
        Self::new("PROGRAM_CLOSED", "program state unavailable")
    }
}
impl std::fmt::Display for CodeModeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}
impl std::error::Error for CodeModeError {}

/// Executor output before applying log and result limits. A missing result counts as an error.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CodeModeRunResult {
    /// JSON returned by the program. None by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Failure takes precedence over a result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<CodeModeError>,
    /// Console lines, empty by default.
    pub logs: Vec<String>,
    /// Additional log payload discarded by the executor.
    pub logs_dropped: Option<DroppedLogs>,
    result_bytes: usize,
}
impl CodeModeRunResult {
    /// Successful return, including an explicit JSON null.
    pub fn success(value: Value) -> Self {
        Self {
            result: Some(value),
            ..Self::default()
        }
    }
    /// Report a public error.
    pub fn failure(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::error(CodeModeError::new(code, message))
    }
    /// Report a typed failure.
    pub fn error(error: CodeModeError) -> Self {
        Self {
            error: Some(error),
            ..Self::default()
        }
    }
    /// Supply console entries in emission order.
    pub fn logs(mut self, lines: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.logs = lines.into_iter().map(Into::into).collect();
        self
    }
}

/// Number and UTF-8 size of discarded log entries.
#[derive(Deserialize, Serialize, Debug)]
pub struct DroppedLogs {
    /// Discarded lines.
    pub entries: u64,
    /// Discarded payload bytes.
    pub bytes: u64,
}

/// Usage for one granted tool or a bounded overflow group.
#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ToolUsage {
    /// Granted name or grouped attempts.
    #[serde(flatten)]
    pub tool: UsageKey,
    /// Total attempts including failures.
    pub calls: u64,
    /// Failed attempts.
    pub failed: u64,
}

/// Group used when attributing attempts to individual tools.
#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
#[derive(PartialEq, Eq)]
pub enum UsageKey {
    /// Name of a granted child.
    Name(String),
    /// Group for non-granted or excess distinct tool names.
    Bucket(String),
}

/// Model-visible publication after application of output limits.
#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProgramOutput {
    /// Child attempts in first-use order.
    pub tools_used: Vec<ToolUsage>,
    /// Console lines within the byte limit.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub logs: Vec<String>,
    /// Discarded log payload, omitted when all lines fit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logs_dropped: Option<DroppedLogs>,
    /// Returned JSON value.
    pub result: Value,
}

pub(crate) fn complete(
    mut run: CodeModeRunResult,
    limits: CodeModeLimits,
    usage: &[ToolUsage],
    result_only: bool,
) -> Result<ProgramOutput, CodeModeError> {
    if let Some(value) = &run.result {
        run.result_bytes = crate::run_engine::encoded_bytes(&value.to_string());
    }
    let mut output = super::output::shape(&json!(run), &json!(limits), &json!(usage), false);
    if let Some(error) = output.as_object_mut().and_then(|map| map.shift_remove("error")) {
        let mut error: CodeModeError = serde_json::from_value(error).map_err(|_| CodeModeError::internal())?;
        if !result_only {
            error.message = diagnostics(&error.message, &output.to_string());
        }
        return Err(error);
    }
    serde_json::from_value(output).map_err(|_| CodeModeError::internal())
}

pub(crate) fn diagnostics(message: &str, report: &str) -> String {
    format!("{message}\n{report}")
}

pub(crate) fn source_message(limit: &str) -> String {
    format!("code must be a string of at most {limit} bytes")
}

impl CodeModeLimits {
    pub(crate) fn admit(&self, source: &str) -> Result<(), CodeModeError> {
        if !super::fits(&json!(source), &json!(self.max_source_bytes), false) {
            let message = source_message(&self.max_source_bytes.to_string());
            return Err(CodeModeError::new(
                "INVALID_ARGUMENTS",
                format!("invalid arguments: {message}"),
            ));
        }
        Ok(())
    }
    pub(crate) fn check(&self) -> Result<(), CodeModeError> {
        super::limits(&json!(self))
            .map(|_| ())
            .map_err(|e| CodeModeError::new("INVALID_LIMIT", e))
    }
}

pub(crate) fn record<'a>(
    rows: &'a mut Vec<ToolUsage>,
    granted: Option<&str>,
) -> Result<&'a mut ToolUsage, CodeModeError> {
    let names = rows
        .iter()
        .filter_map(|row| match &row.tool {
            UsageKey::Name(name) => Some(name),
            UsageKey::Bucket(_) => None,
        })
        .collect::<Vec<_>>();
    let selector = super::output::usage(&json!(granted), &json!(names));
    let key: UsageKey = serde_json::from_value(selector).map_err(|_| CodeModeError::internal())?;
    let row = match rows.iter().position(|row| row.tool == key) {
        Some(index) => rows.get_mut(index),
        None => {
            rows.push(ToolUsage {
                tool: key,
                calls: 0,
                failed: 0,
            });
            rows.last_mut()
        }
    }
    .ok_or_else(CodeModeError::internal)?;
    row.calls = row.calls.saturating_add(1);
    Ok(row)
}

use super::NestedSchema;
/// Retained value together with its source.
pub struct NestedLoadResult {
    /// Stored result, unchanged.
    pub value: Value,
    /// Original validation status.
    pub schema: NestedSchema,
    /// Identity of the child that produced this value.
    pub provenance: Provenance,
}

/// Source of a retained value.
pub struct Provenance {
    /// Granted tool.
    pub tool_name: String,
    /// Child call identifier.
    pub call_id: String,
    /// Parent program call identifier.
    pub parent_call_id: String,
    /// Milliseconds since the Unix epoch.
    pub stored_at: u64,
}

/// How a guest calls the tool bridge. Asynchronous calls are the default.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CallStyle {
    /// Tool calls return promises.
    #[default]
    Async,
    /// A synchronous executor supplies the result directly.
    Direct,
}

/// Prepare guest source for the code-mode bridge. No code is executed by this function.
pub fn normalize_code(source: &str, style: CallStyle) -> String {
    super::program::normalize(source, style == CallStyle::Direct, false)
}

/// Render complete TypeScript declarations for the granted tools.
/// The UTF-8 budget defaults to 24 KiB. A smaller budget can produce an empty string.
pub fn render_code_mode_types(
    tools: &[super::ProgramTool],
    style: CallStyle,
    max_bytes: Option<u32>,
) -> Result<String, CodeModeError> {
    render_declarations(tools, style, max_bytes.map(f64::from))
}

pub(super) fn render_declarations(
    tools: &[super::ProgramTool],
    style: CallStyle,
    max_bytes: Option<f64>,
) -> Result<String, CodeModeError> {
    let declarations = serde_json::to_value(tools).map_err(|_| CodeModeError::internal())?;
    let options = json!({
        "callStyle": if style == CallStyle::Direct {"direct"} else {"async"},
        "maxBytes": max_bytes,
    });
    super::declarations::render(&declarations, &options, super::declarations::Text::Unicode)
        .map_err(|error| CodeModeError::new("INVALID_LIMIT", error))
}

impl CodeModeLimits {
    /// Validate every ceiling without opening a guest. Start with Self::default() to inherit SDK defaults.
    pub fn validate(&self) -> Result<(), CodeModeError> {
        self.check()
    }
}
