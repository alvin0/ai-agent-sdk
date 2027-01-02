//! Shared renderer for ordinary sessions, custom execution, and tool helpers.
use super::{ToolFailure, ToolResult, text_block};
use crate::run_engine::ToolErrorModelInput;
use crate::run_engine::{
    ToolOutcome,
    agent::{Error, local_outcome},
    protocol::ToolSettlementOutcome,
    thrown::Thrown,
};
use crate::tool::errors::{self, DEFAULT_CONTENT_PREFIX, TOOL_ERROR_CODES, ToolErrorDisposition};
use serde_json::Value;
use std::{borrow::Cow, sync::Arc};
type Render = dyn Fn(&ToolErrorModelInput) -> Result<String, Error> + Send + Sync;

/// Model-facing tool failure text. Standard formatting includes the code and safe message.
pub type ToolErrorRendering = errors::Renderer<Arc<Render>>;
impl ToolErrorRendering {
    /// Bind an application renderer. The callback receives just the public code and message.
    pub fn custom(render: impl Fn(&ToolErrorModelInput) -> Result<String, Error> + Send + Sync + 'static) -> Self {
        Self::capture(Some(Arc::new(render)), false)
    }

    /// Invoke the registered renderer for a candidate failure. Missing and failed callbacks select the default.
    pub fn render(&self, input: &ToolErrorModelInput) -> Option<String> {
        let Ok(text) = self.invoke(|render| Ok::<_, std::convert::Infallible>(render(input).ok()));
        text
    }
}

/// Render a default failure as the model will see it. Borrow successes and unchanged results.
pub fn render_tool_error<'a>(result: &'a ToolResult, rendering: &ToolErrorRendering) -> Cow<'a, ToolResult> {
    result.rendered(rendering.mode(), |failure| rendering.render(failure))
}

use std::convert::Infallible;

pub use errors::ToolRendering;
use errors::{ErrorContent, RenderPlan};

/// A tool's safe public failure. Convert with Into to return it from a typed tool.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolError {
    /// Stable application code. Defaults to TOOL_FAILED.
    pub code: String,
    /// Safe text to return to the caller and model.
    pub message: String,
    /// Whether to stop the turn. Ordinary tool errors respond to the model.
    pub disposition: ToolErrorDisposition,
}

impl ToolError {
    /// Publish a failure and let the model respond. Defaults to TOOL_FAILED.
    pub fn respond_to_model(message: impl Into<String>) -> Self {
        Self {
            code: TOOL_ERROR_CODES.failed.into(),
            message: message.into(),
            disposition: ToolErrorDisposition::RespondToModel,
        }
    }
    /// End the run with this error. Defaults to TOOL_FAILED.
    pub fn fatal(message: impl Into<String>) -> Self {
        Self {
            disposition: ToolErrorDisposition::Fatal,
            ..Self::respond_to_model(message)
        }
    }
    /// Replace the default failure code.
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = code.into();
        self
    }
    /// Extract a classified tool failure. Other SDK failures have no tool-specific fields.
    pub fn of(error: &Error) -> Option<Self> {
        let (Error::Tool { message, code } | Error::FatalTool { message, code }) = error else {
            return None;
        };
        Some(Self {
            message: message.clone(),
            code: code.clone(),
            disposition: tool_error_disposition(error),
        })
    }
}
impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for ToolError {}

impl From<ToolError> for Error {
    fn from(error: ToolError) -> Self {
        let ToolError {
            message,
            code,
            disposition,
        } = error;
        match disposition {
            ToolErrorDisposition::Fatal => Self::FatalTool { message, code },
            ToolErrorDisposition::RespondToModel => Self::Tool { message, code },
        }
    }
}

/// Only an explicitly fatal tool error ends a turn.
pub fn tool_error_disposition(error: &Error) -> ToolErrorDisposition {
    ToolErrorDisposition::of(matches!(error, Error::FatalTool { .. }))
}

/// Both exclusive and scheduled tool receipts carry the same thrown error to settlement.
pub(in crate::run_engine) fn body_outcome(result: Result<Value, Error>) -> ToolOutcome {
    if let Err(Error::FatalTool { message, code }) = result {
        let thrown = Thrown::fatal_tool(code, message);
        let mut outcome = thrown.outcome();
        outcome.unshared = Some(Box::new(thrown));
        return outcome;
    }
    local_outcome(result)
}

pub(in crate::run_engine) fn settlement(reply: Result<Value, Error>) -> ToolSettlementOutcome {
    ToolSettlementOutcome::from(body_outcome(reply)).unreviewed()
}

/// Create a failure with the original error text and no metadata or additional context.
pub fn tool_failure(message: impl Into<String>, code: impl Into<String>) -> Result<ToolResult, Error> {
    ToolResult::failed(code, message)
}

impl ToolResult {
    /// Code and safe message, present only for failures.
    pub fn error(&self) -> Option<&ToolFailure> {
        self.error.as_ref()
    }

    fn plan(&self, mode: ToolRendering) -> RenderPlan {
        let Some(error) = self.error.as_ref() else {
            return RenderPlan::Preserve;
        };
        let Ok(plan) = errors::render_plan(
            mode,
            self.is_error,
            || {
                Ok::<_, Infallible>(match self.content.as_slice() {
                    [block] => Some(block),
                    _ => None,
                })
            },
            |block, fact| {
                Ok(match fact {
                    ErrorContent::Text => block.kind == "text",
                    ErrorContent::Original => {
                        block
                            .fields
                            .get("text")
                            .and_then(Value::as_str)
                            .and_then(|text| text.strip_prefix(DEFAULT_CONTENT_PREFIX))
                            == Some(error.message.as_str())
                    }
                })
            },
        );
        plan
    }

    pub(in crate::run_engine) fn rendering_candidate(&self) -> Option<&ToolFailure> {
        self.error
            .as_ref()
            .filter(|_| self.plan(ToolRendering::Custom) == RenderPlan::Call)
    }

    /// Apply the session rendering rules. Borrow unchanged results and preserve custom content.
    pub fn rendered(&self, mode: ToolRendering, render: impl FnOnce(&ToolFailure) -> Option<String>) -> Cow<'_, Self> {
        let text = match self.plan(mode) {
            RenderPlan::Preserve => return Cow::Borrowed(self),
            RenderPlan::Standard => None,
            RenderPlan::Call => self.error.as_ref().and_then(render),
        };
        let mut result = self.clone();
        result.accept_rendered_error(text);
        Cow::Owned(result)
    }

    pub(in crate::run_engine) fn accept_rendered_error(&mut self, text: Option<String>) {
        if let Some(error) = self.rendering_candidate() {
            let Ok(text) = errors::rendering(
                text,
                |s| errors::usable_rendering(s),
                || Ok::<_, Infallible>(errors::default_rendering(&error.code, &error.message)),
            );
            self.content = vec![text_block(text)];
        }
    }
}
