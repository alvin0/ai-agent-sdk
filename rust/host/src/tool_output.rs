//! Application callbacks for tool error text.
use crate::{Error, ToolErrorModelInput, ToolResult, core::run_engine::ToolRendering};
use std::{borrow::Cow, sync::Arc};

type Render = dyn Fn(&ToolErrorModelInput) -> Result<String, Error> + Send + Sync;

/// Model-facing tool failure text. Default includes the error code and safe message.
#[derive(Clone, Default)]
pub enum ToolErrorRendering {
    /// Use the SDK's default rendering.
    #[default]
    Standard,
    /// Keep the original error prefix without adding a code.
    Legacy,
    /// Render only default failure blocks. Blank text or an error selects standard rendering.
    Custom(Arc<Render>),
}

impl ToolErrorRendering {
    /// Bind an application renderer. The callback receives just the public code and message.
    pub fn custom(render: impl Fn(&ToolErrorModelInput) -> Result<String, Error> + Send + Sync + 'static) -> Self {
        Self::Custom(Arc::new(render))
    }

    pub(crate) fn mode(&self) -> ToolRendering {
        match self {
            Self::Standard => ToolRendering::Standard,
            Self::Legacy => ToolRendering::Legacy,
            Self::Custom(_) => ToolRendering::Custom,
        }
    }

    pub(crate) fn render(&self, input: &ToolErrorModelInput) -> Option<String> {
        let Self::Custom(render) = self else { return None };
        render(input).ok()
    }
}

/// Render a default failure as the model will see it. Borrow successes and unchanged results.
pub fn render_tool_error<'a>(result: &'a ToolResult, rendering: &ToolErrorRendering) -> Cow<'a, ToolResult> {
    result.rendered(rendering.mode(), |failure| rendering.render(failure))
}
