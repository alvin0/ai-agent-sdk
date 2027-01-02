//! Decisions for projecting tool errors to the model and across program boundaries.

pub const RESPOND: &str = "respond-to-model";
pub const FATAL: &str = "fatal";
pub const PRIVATE_PROGRAM_FAILURE: &str = "The program call failed";
pub const DEFAULT_CONTENT_PREFIX: &str = "Error: ";
pub const CODE_PREFIX: &str = "[";
pub const CODE_SEPARATOR: &str = "] ";

pub fn disposition(fatal: bool) -> &'static str {
    match ToolErrorDisposition::of(fatal) {
        ToolErrorDisposition::Fatal => FATAL,
        ToolErrorDisposition::RespondToModel => RESPOND,
    }
}

pub fn hide_exception(public_only: bool, explicitly_respond: bool) -> bool {
    public_only && !explicitly_respond
}

pub fn usable_rendering(text: &str) -> bool {
    !text.trim_matches(super::arguments::is_whitespace).is_empty()
}

pub fn default_rendering(code: &str, message: &str) -> String {
    format!("{CODE_PREFIX}{code}{CODE_SEPARATOR}{message}")
}

/// Disposition of an application tool error. Ordinary failures answer the model.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ToolErrorDisposition {
    /// Publish the failure as a tool result. The default.
    #[default]
    RespondToModel,
    /// Stop the turn after settling the failed call.
    Fatal,
}

impl ToolErrorDisposition {
    /// Classify an application error. Only an explicitly fatal tool error ends the run.
    pub fn of(fatal: bool) -> Self {
        if fatal { Self::Fatal } else { Self::RespondToModel }
    }
}

/// Stable codes used in tool reports. Application failures may also carry custom codes.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct ToolErrorCodes {
    /// Not in the active catalog.
    pub unknown_tool: &'static str,
    /// Arguments violate the declared schema.
    pub invalid_arguments: &'static str,
    /// Arguments cannot be parsed.
    pub malformed_arguments: &'static str,
    /// Execution deadline.
    pub timeout: &'static str,
    /// Cancelled during execution.
    pub aborted: &'static str,
    /// Cancelled before execution.
    pub aborted_before_dispatch: &'static str,
    /// A policy refused the call.
    pub denied: &'static str,
    /// Invalid return value.
    pub invalid_result: &'static str,
    /// Default failure.
    pub failed: &'static str,
    /// No calls remaining.
    pub budget_exhausted: &'static str,
    /// Persistence failed before dispatch.
    pub checkpoint_failed: &'static str,
    /// Work did not acknowledge cancellation.
    pub teardown_timeout: &'static str,
}

/// Built-in tool error codes.
pub const TOOL_ERROR_CODES: ToolErrorCodes = ToolErrorCodes {
    unknown_tool: "UNKNOWN_TOOL",
    invalid_arguments: "INVALID_ARGUMENTS",
    malformed_arguments: "MALFORMED_ARGUMENTS",
    timeout: "TOOL_TIMEOUT",
    aborted: "TOOL_ABORTED",
    aborted_before_dispatch: "TOOL_ABORTED_BEFORE_DISPATCH",
    denied: "TOOL_DENIED",
    invalid_result: "INVALID_TOOL_RESULT",
    failed: "TOOL_FAILED",
    budget_exhausted: "TOOL_BUDGET_EXHAUSTED",
    checkpoint_failed: "CHECKPOINT_FAILED",
    teardown_timeout: "TOOL_TEARDOWN_TIMEOUT",
};

/// Turn-wide policy when a tool produces more tokens than its limit.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ToolOutputOverflowPolicy {
    /// Store full text when a store is available, otherwise truncate.
    #[default]
    Auto,
    /// Always truncate, even with a store.
    Truncate,
    /// Request storage with the same fallback if saving fails or there is no store.
    Spill,
}

impl ToolOutputOverflowPolicy {
    pub(crate) fn resolve(value: Option<&str>) -> Self {
        match value {
            Some("truncate") => Self::Truncate,
            Some("spill") => Self::Spill,
            _ => Self::Auto,
        }
    }

    /// Whether the run should offer oversized output to a configured store.
    pub fn uses_store(self, available: bool) -> bool {
        available && self != Self::Truncate
    }
}

/// Model-facing tool failure text. Default includes the error code and safe message.
#[derive(Clone, Default)]
pub enum Renderer<T> {
    /// Use the SDK's default rendering.
    #[default]
    Standard,
    /// Keep the original error prefix without adding a code.
    Legacy,
    /// Render only default failure blocks. Blank text or an error selects standard rendering.
    Custom(T),
}

impl<T> Renderer<T> {
    /// Capture the host option once. Omission selects standard formatting, false preserves the original.
    pub fn capture(callback: Option<T>, disabled: bool) -> Self {
        match callback {
            Some(render) => Self::Custom(render),
            None if disabled => Self::Legacy,
            None => Self::Standard,
        }
    }

    /// Verify that a captured custom callback is callable before installing it.
    pub fn checked(self, callable: impl FnOnce(&T) -> bool) -> Result<Self, &'static str> {
        if let Self::Custom(ref value) = self
            && !callable(value)
        {
            return Err("toolErrorRendering must be false or a function");
        }
        Ok(self)
    }

    /// Ask the callback only on a custom path. Errors select the standard text.
    pub fn invoke<S, E>(&self, call: impl FnOnce(&T) -> Result<Option<S>, E>) -> Result<Option<S>, E> {
        if let Self::Custom(handler) = self {
            call(handler)
        } else {
            Ok(None)
        }
    }

    /// Select the eligible rendering path before any callback.
    pub fn mode(&self) -> ToolRendering {
        match self {
            Self::Standard => ToolRendering::Standard,
            Self::Legacy => ToolRendering::Legacy,
            Self::Custom(_) => ToolRendering::Custom,
        }
    }
}

/// Form the initial model-facing text before optional rendering.
pub fn failure_text(message: &str) -> String {
    format!("{DEFAULT_CONTENT_PREFIX}{message}")
}

/// How the host wants to render the standard content of failures.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ToolRendering {
    /// Use the error code and message. The default.
    #[default]
    Standard,
    /// Keep the original text.
    Legacy,
    /// Ask the application for replacement text.
    Custom,
}

impl ToolRendering {
    pub(crate) fn disabled(self) -> bool {
        self == Self::Legacy
    }
    pub(crate) fn customized(self) -> bool {
        self == Self::Custom
    }
}

/// What the host needs to read to recognize the standard error block.
pub enum ErrorContent {
    /// The block is a text block.
    Text,
    /// The text has the original prefix and message.
    Original,
}

/// Preserve a result, use default formatting or invoke the renderer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenderPlan {
    /// Keep the original object.
    Preserve,
    /// Format the code and message.
    Standard,
    /// Request replacement text from the application.
    Call,
}

/// Consult the block only for enabled failures. Leave custom content unchanged.
pub fn render_plan<T, E>(
    mode: ToolRendering,
    failure: bool,
    single: impl FnOnce() -> Result<Option<T>, E>,
    check: impl Fn(&T, ErrorContent) -> Result<bool, E>,
) -> Result<RenderPlan, E> {
    if !failure || mode.disabled() {
        return Ok(RenderPlan::Preserve);
    }
    let Some(block) = single()? else {
        return Ok(RenderPlan::Preserve);
    };
    if !check(&block, ErrorContent::Text)? || !check(&block, ErrorContent::Original)? {
        return Ok(RenderPlan::Preserve);
    }
    Ok(if mode.customized() {
        RenderPlan::Call
    } else {
        RenderPlan::Standard
    })
}

/// Select custom output only when it is a usable string.
pub fn rendering<T, E>(
    rendered: Option<T>,
    usable: impl FnOnce(&T) -> bool,
    fallback: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if let Some(value) = rendered
        && usable(&value)
    {
        return Ok(value);
    }
    fallback()
}
