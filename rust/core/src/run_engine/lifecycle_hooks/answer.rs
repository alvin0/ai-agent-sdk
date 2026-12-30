//! Standalone and registered handlers share response fields with command and HTTP hooks.
use super::{Decision, Output, typed::HookOutput};
use crate::{model::ContentBlock, run_engine::agent::Error};
use serde_json::Value;

impl HookOutput {
    pub(super) fn capture(mut self, id: super::HookId) -> Output {
        use super::value::{Replacement, Shape};
        let retained = |input: &Value| Replacement {
            shape: Shape::from_data(input),
            handle: super::HostValue(id.0),
        };
        self.0.updated_args = self.0.arguments.as_ref().map(retained);
        self.0.updated_result = self
            .0
            .blocks
            .as_ref()
            .map(|blocks| retained(&serde_json::json!(blocks)));
        self.0
    }

    pub(crate) fn mapped(mut value: Value) -> Result<Self, Error> {
        if value.is_null() {
            return Ok(Self::default());
        }
        // Native results contain the values themselves. JavaScript callbacks retain their own
        // replacements and include the corresponding handles and shapes in the receipt.
        let take = |key: &str, value: &mut Value| value.as_object_mut().and_then(|v| v.remove(key));
        let args = take("updatedArgs", &mut value);
        let blocks = take("updatedResult", &mut value)
            .map(serde_json::from_value)
            .transpose()
            .map_err(|err| Error::host(err.to_string()))?;
        let mut output: Output = serde_json::from_value(value).map_err(|err| Error::host(err.to_string()))?;
        output.arguments = args;
        output.blocks = blocks;
        Ok(Self(output))
    }

    /// Decision requested by the handler, absent for informational replies.
    pub fn decision(&self) -> Option<Decision> {
        self.0.decision
    }

    /// Explanation accompanying a decision, absent by default.
    pub fn reason(&self) -> Option<&str> {
        self.0.reason.as_deref()
    }

    /// Set an explicit decision. By default the handler abstains.
    pub fn decide(mut self, decision: Decision) -> Self {
        self.0.decision = Some(decision);
        self
    }

    /// Explain the decision. No explanation is assumed by default.
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.0.reason = Some(reason.into());
        self
    }

    /// True unless the handler explicitly requested termination.
    pub fn should_continue(&self) -> bool {
        self.0.proceed != Some(false)
    }

    /// Explanation of an early stop, absent by default.
    pub fn stop_reason(&self) -> Option<&str> {
        self.0.stop_reason.as_deref()
    }

    /// New prompt for UserPromptSubmit, absent by default.
    pub fn replacement_prompt(&self) -> Option<&str> {
        self.0.updated_prompt.as_deref()
    }

    /// Proposed replacement arguments. JSON null is distinct from no change.
    pub fn replacement_arguments(&self) -> Option<&Value> {
        self.0.arguments.as_ref()
    }

    /// Replace tool arguments before authorization. The original arguments are preserved by default.
    pub fn updated_args(mut self, args: Value) -> Self {
        self.0.arguments = Some(args);
        self
    }

    /// New content for a successful tool, absent by default.
    pub fn replacement_result(&self) -> Option<&[ContentBlock]> {
        self.0.blocks.as_deref()
    }

    /// Replace successful model-facing tool content. No replacement is made by default.
    pub fn updated_result(mut self, content: impl IntoIterator<Item = ContentBlock>) -> Self {
        self.0.blocks = Some(content.into_iter().collect());
        self
    }

    /// Extra instructions for the summary model, absent by default.
    pub fn instructions(&self) -> Option<&str> {
        self.0.custom_instructions.as_deref()
    }

    /// Supply extra compaction instructions. Defaults to none.
    pub fn custom_instructions(mut self, text: impl Into<String>) -> Self {
        self.0.custom_instructions = Some(text.into());
        self
    }
}
