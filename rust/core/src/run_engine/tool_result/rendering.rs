use super::{ToolFailure, ToolResult, text_block};
use crate::tool::errors::{DEFAULT_CONTENT_PREFIX, default_rendering, usable_rendering};
use serde_json::Value;

impl ToolResult {
    pub(in crate::run_engine) fn rendering_candidate(&self) -> Option<&ToolFailure> {
        let error = self.error.as_ref()?;
        let [block] = self.content.as_slice() else { return None };
        let text = block.fields.get("text").and_then(Value::as_str)?;
        (self.is_error
            && block.kind == "text"
            && text.strip_prefix(DEFAULT_CONTENT_PREFIX) == Some(error.message.as_str()))
        .then_some(error)
    }

    pub(in crate::run_engine) fn accept_rendered_error(&mut self, text: Option<String>) {
        if let Some(error) = self.rendering_candidate() {
            let text = text
                .filter(|text| usable_rendering(text))
                .unwrap_or_else(|| default_rendering(&error.code, &error.message));
            self.content = vec![text_block(text)];
        }
    }
}
