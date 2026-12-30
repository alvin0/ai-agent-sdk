use super::{Fault, ToolOutcome, ToolResult, protocol::ToolFailure, wire};
use crate::model::{ContentBlock, ExtraFields};
use crate::tool::errors::DEFAULT_CONTENT_PREFIX;
use crate::tool::result::not_lossless;
use serde_json::{Value, json};

mod budget;
mod rendering;
pub(in crate::run_engine) use budget::TokenLimit;
pub(in crate::run_engine) mod spill;

impl ToolOutcome {
    pub(super) fn project(self, legacy_errors: bool) -> Result<ToolResult, Fault> {
        if let Some(mut result) = self.supplied {
            if !legacy_errors {
                result.accept_rendered_error(None);
            }
            return Ok(*result);
        }
        let authored = self.content.is_some() || self.meta.is_some();
        let object_meta = self.object_meta;
        let mut result = self.project_nested(legacy_errors)?;
        if !authored {
            return Ok(result);
        }
        // The host checked the object before toJSON could turn it into a scalar.
        let meta = object_meta.then(|| result.meta.take());
        let mut result = result.checked()?;
        if let Some(value) = meta {
            result.meta = value;
        }
        Ok(result)
    }

    /// The result of a nested call stays outside the history. The content that
    /// its tool wrote needs no further check.
    pub(super) fn project_nested(self, legacy_errors: bool) -> Result<ToolResult, Fault> {
        if let Some(mut result) = self.supplied {
            if !legacy_errors {
                result.accept_rendered_error(None);
            }
            return Ok(*result);
        }
        let Self {
            supplied: _,
            value,
            additional_context,
            concludes_turn,
            error,
            facts,
            uncaptured_tool,
            content,
            meta,
            render_error,
            rendered_value,
            admitted: _,
            budget_declined: _,
            object_meta: _,
            unshared: _,
        } = self;
        let error = match (crate::json_graph(0, facts, 0), uncaptured_tool) {
            (1, None) => error,
            (0, Some(tool)) => {
                let (code, message) = not_lossless(&tool);
                Some(ToolFailure {
                    extra: Default::default(),
                    code: code.into(),
                    message,
                })
            }
            _ => return Err(Fault::CompletionKind),
        };
        let is_error = error.is_some();
        let content = match (content, &error) {
            (Some(content), _) => content,
            (None, Some(error)) => vec![text_block(format!("{DEFAULT_CONTENT_PREFIX}{}", error.message))],
            (None, None) => vec![text_block(render_value(value.as_ref())?)],
        };
        let meta = render_error.map_or(meta, |error| Some(json!({"renderError": error})));
        let mut result = ToolResult {
            invalid: None,
            undefined_fields: None,
            extra: Default::default(),
            is_error,
            error,
            value: (!is_error && !rendered_value).then_some(value).flatten(),
            content,
            meta,
            additional_context,
            concludes_turn: (!is_error && concludes_turn).then_some(true),
        };
        // The model reads the code of an error too. What a policy wrote for it stays as it is.
        if !legacy_errors {
            result.accept_rendered_error(None);
        }
        Ok(result)
    }
}

pub(super) fn text_block(text: String) -> ContentBlock {
    ContentBlock {
        kind: "text".into(),
        fields: ExtraFields::from_iter([("text".into(), Value::String(text))]),
    }
}

fn render_value(value: Option<&Value>) -> Result<String, Fault> {
    match value {
        None => Ok("(no output)".into()),
        Some(Value::String(text)) if text.is_empty() => Ok("(empty)".into()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(value) => serde_json::to_string_pretty(value)
            .map(crate::js_json_utf16::escape_embedded_json)
            .map_err(|_| Fault::HostFailure),
    }
}

impl ToolResult {
    fn fits_retention(&self, limit: u64) -> bool {
        let [block] = self.content.as_slice() else { return false };
        if self.error.is_some()
            || self.extra.is_some()
            || self.meta.is_some()
            || !self.additional_context.is_empty()
            || block.kind != "text"
            || block.fields.len() != 1
        {
            return false;
        }
        let Some(text) = block.fields.get("text").and_then(Value::as_str) else {
            return false;
        };
        // 128 covers the fixed keys, delimiters and booleans. Each UTF-8 byte
        // expands to at most six bytes when escaped. Numbers fit in 32 bytes.
        let quoted = |s: &str| (s.len() as u64).saturating_mul(6).saturating_add(2);
        let scalar = |v: &Value| match v {
            Value::String(s) => quoted(s),
            Value::Null | Value::Bool(_) | Value::Number(_) => 32,
            _ => u64::MAX,
        };
        let value = match &self.value {
            None => 0,
            Some(Value::Object(fields)) if fields.len() <= 16 => fields.iter().fold(2_u64, |sum, (key, v)| {
                sum.saturating_add(quoted(key))
                    .saturating_add(2)
                    .saturating_add(scalar(v))
            }),
            Some(v) => scalar(v),
        };
        128_u64.saturating_add(quoted(text)).saturating_add(value) <= limit
    }

    pub(super) fn bound_retention(self, limit: Option<u64>) -> Result<Self, Fault> {
        let limit = limit.unwrap_or(crate::tool::result::RESULT_BYTES);
        // Avoid allocating a second JSON document just to measure small, shallow replies.
        if self.fits_retention(limit) {
            return Ok(self);
        }
        let encoded = wire::encode(&self).map_err(|_| Fault::HostFailure)?;
        let bytes = wire::encoded_bytes(&encoded);
        if u64::try_from(bytes).is_ok_and(|bytes| bytes <= limit) {
            return Ok(self);
        }
        let message = format!("tool result exceeds the {limit}-byte retention limit");
        Ok(Self {
            invalid: None,
            undefined_fields: None,
            extra: Default::default(),
            is_error: true,
            content: vec![text_block(format!("{DEFAULT_CONTENT_PREFIX}{message}"))],
            error: Some(ToolFailure {
                extra: Default::default(),
                code: "INVALID_TOOL_RESULT".into(),
                message,
            }),
            value: None,
            meta: None,
            additional_context: vec![],
            concludes_turn: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_receipts_are_validated_before_rendering() -> Result<(), Box<dyn std::error::Error>> {
        let invalid: ToolOutcome = serde_json::from_str(r#"{"facts":4,"uncapturedTool":"read"}"#)?;
        let result = invalid.project(false)?;
        assert_eq!(result.error.map(|e| e.code).as_deref(), Some("INVALID_TOOL_RESULT"));
        let inconsistent: ToolOutcome = serde_json::from_str(r#"{"facts":0,"uncapturedTool":"read"}"#)?;
        assert!(matches!(inconsistent.project(false), Err(Fault::CompletionKind)));
        Ok(())
    }

    #[test]
    fn retention_shortcut_respects_exact_limits_and_escaping() -> Result<(), Box<dyn std::error::Error>> {
        for value in [json!({"x\n": "\u{0}é\""}), json!(1e-7), json!({"nested":[1,2]})] {
            let result = ToolOutcome {
                value: Some(value.clone()),
                concludes_turn: true,
                ..Default::default()
            }
            .project(false)?;
            let size = u64::try_from(wire::history_width(&result)?.1)?;
            assert!(!result.fits_retention(size - 1));
            assert!(result.clone().bound_retention(Some(size - 1))?.is_error);
            assert!(!result.clone().bound_retention(Some(size))?.is_error);
            assert_eq!(result.fits_retention(4096), value.get("nested").is_none());
        }
        Ok(())
    }
}
