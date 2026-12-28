//! Project the checked decision of a post-tool interceptor.
use super::{Fault, ToolResult, protocol::ToolFailure};
use crate::model::ContentBlock;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Decision {
    Accept,
    Accepted {
        result: super::protocol::supplied::Supplied,
        #[serde(skip_serializing_if = "Option::is_none")]
        undefined_fields: Option<std::sync::Arc<Vec<Vec<String>>>>,
    },
    Replace {
        #[serde(skip_serializing_if = "Option::is_none")]
        message_text: Option<Vec<String>>,
        content: Vec<ContentBlock>,
        meta: Option<Value>,
    },
    Block {
        #[serde(skip_serializing_if = "Option::is_none")]
        message_text: Option<Vec<String>>,
        feedback: Vec<ContentBlock>,
        code: Option<String>,
    },
}

impl Decision {
    pub(super) fn apply(self, executed: ToolResult) -> Result<ToolResult, Fault> {
        match self {
            Self::Accept => Ok(executed),
            Self::Accepted {
                result,
                undefined_fields,
            } => {
                let mut reviewed = result.reviewed()?;
                reviewed.undefined_fields = undefined_fields;
                Ok(reviewed)
            }
            decision => decision.apply_nested(executed).checked(),
        }
    }

    /// The result of a nested call stays outside the history.
    pub(super) fn apply_nested(self, executed: ToolResult) -> ToolResult {
        match self {
            Self::Accept => executed,
            Self::Accepted { result, .. } => result.nested().accept().map_or(executed, |r| *r),
            Self::Replace {
                content,
                meta,
                message_text,
            } => {
                let error = executed.is_error.then(|| failure(&content, None, true, message_text));
                ToolResult {
                    invalid: None,
                    undefined_fields: None,
                    extra: Default::default(),
                    is_error: executed.is_error,
                    error,
                    content,
                    meta,
                    value: None,
                    additional_context: Vec::new(),
                    concludes_turn: if executed.is_error {
                        None
                    } else {
                        executed.concludes_turn
                    },
                }
            }
            Self::Block {
                feedback,
                code,
                message_text,
            } => ToolResult {
                invalid: None,
                undefined_fields: None,
                extra: Default::default(),
                is_error: true,
                error: Some(failure(&feedback, code, false, message_text)),
                content: feedback,
                meta: None,
                value: None,
                additional_context: Vec::new(),
                concludes_turn: None,
            },
        }
    }
}

fn failure(
    feedback: &[ContentBlock],
    code: Option<String>,
    replace: bool,
    message_text: Option<Vec<String>>,
) -> ToolFailure {
    let text = if let Some(lines) = &message_text {
        lines
            .iter()
            .map(String::as_str)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
    } else {
        feedback
            .iter()
            .filter(|block| block.kind == "text")
            .filter_map(|block| block.fields.get("text").and_then(Value::as_str))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
    };
    let fallback = if replace {
        "the tool result was replaced by policy"
    } else {
        "the result was blocked by policy"
    };
    ToolFailure {
        extra: Default::default(),
        code: code.unwrap_or_else(|| "TOOL_DENIED".to_owned()),
        message: if text.is_empty() {
            fallback.to_owned()
        } else {
            text.join("\n")
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{Decision, ToolResult};
    use serde_json::json;

    #[test]
    fn post_tool_decisions_never_promote_a_failed_execution() -> Result<(), Box<dyn std::error::Error>> {
        let original: ToolResult = serde_json::from_value(json!({
            "isError": true, "error": {"code": "TOOL_FAILED", "message": "tool returned an error"},
            "content": [{"type":"text","text":"original"}]
        }))?;
        let decision: Decision = serde_json::from_value(json!({
            "kind":"replace","content":[{"type":"text","text":"safe feedback"}],
            "meta":{"source":"policy"}
        }))?;
        let result = decision.apply(original)?;
        assert_eq!(
            serde_json::to_value(result)?,
            json!({
                "isError":true,"error":{"code":"TOOL_DENIED","message":"safe feedback"},
                "content":[{"type":"text","text":"safe feedback"}],"meta":{"source":"policy"}
            })
        );
        Ok(())
    }
}
