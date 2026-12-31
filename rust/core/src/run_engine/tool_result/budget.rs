//! Model output retention policy, applied in the Rust run before publication.
use super::{
    super::{AgentRun, Fault},
    ToolResult, text_block,
};
use crate::model::ContentBlock;
use serde::{Deserialize, Deserializer, de};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug)]
pub(in crate::run_engine) struct TokenLimit(u64);

impl From<u32> for TokenLimit {
    fn from(value: u32) -> Self {
        Self(u64::from(value))
    }
}

impl<'de> Deserialize<'de> for TokenLimit {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let limit = u64::deserialize(input)?;
        if !(1..=9_007_199_254_740_991).contains(&limit) {
            return Err(de::Error::custom(
                "tool result token limit must be a positive safe integer",
            ));
        }
        Ok(Self(limit))
    }
}

use super::spill::{Overflow, Record};

impl AgentRun {
    pub(in crate::run_engine) fn bound_tool_output(&self, name: &str, result: ToolResult) -> Result<ToolResult, Fault> {
        let verdict = self.plan_tool_output(name, &result);
        let result = match verdict {
            Some(overflow) => result.finish_output_overflow(overflow, None),
            None => result,
        };
        result.bound_retention(self.config.max_tool_result_bytes)
    }

    pub(in crate::run_engine) fn plan_tool_output(&self, name: &str, result: &ToolResult) -> Option<Overflow> {
        let turn = self.config.max_tool_result_tokens.unwrap_or(TokenLimit(10_000));
        let declared = self.tool_catalog.get(name).and_then(|tool| tool.max_output_tokens);
        result.plan_text_overflow(declared.map_or(turn.0, |tool| crate::tool::result::smaller(turn.0, tool.0)))
    }
}

impl ToolResult {
    fn plan_text_overflow(&self, maximum: u64) -> Option<Overflow> {
        let estimated = self.content.iter().filter_map(text).fold(0_u64, |total, block| {
            let width = if block.is_ascii() {
                block.len()
            } else {
                crate::js_json_utf16::text_size(block).0
            };
            total.saturating_add(u64::try_from(crate::tool::result::text_tokens(width)).unwrap_or(u64::MAX))
        });
        (estimated > maximum).then(|| Overflow {
            maximum,
            estimated,
            text: self.content.iter().filter_map(text).collect::<Vec<_>>().join("\n"),
        })
    }

    pub(in crate::run_engine) fn finish_output_overflow(mut self, overflow: Overflow, record: Option<Record>) -> Self {
        let (preview, field, metadata) = overflow.render(record);
        let mut replacement = Some(preview);
        self.content = self
            .content
            .into_iter()
            .filter_map(|block| {
                if block.kind == "text" {
                    replacement.take().map(text_block)
                } else {
                    Some(block)
                }
            })
            .collect();
        let mut meta = match self.meta.take() {
            Some(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        meta.insert(field.into(), metadata);
        self.meta = Some(Value::Object(meta));
        self
    }
}

fn text(block: &ContentBlock) -> Option<&str> {
    if block.kind == "text" {
        block.fields.get("text").and_then(Value::as_str)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{TokenLimit, ToolResult, text};

    fn limit(result: ToolResult, maximum: u64) -> ToolResult {
        match result.plan_text_overflow(maximum) {
            Some(overflow) => result.finish_output_overflow(overflow, None),
            None => result,
        }
    }
    use serde_json::json;

    #[test]
    fn checks_safe_integer_limits_at_ingress() {
        for limit in ["0", "-1", "0.5", "9007199254740992", "\"8\""] {
            assert!(serde_json::from_str::<TokenLimit>(limit).is_err(), "{limit}");
        }
        assert_eq!(
            serde_json::from_str::<TokenLimit>("9007199254740991")
                .map(|limit| limit.0)
                .ok(),
            Some(9_007_199_254_740_991)
        );
    }

    #[test]
    fn mixed_output_preserves_the_first_text_position_and_other_fields() -> serde_json::Result<()> {
        let result: ToolResult = serde_json::from_value(json!({
            "content": [
                { "type": "image", "url": "https://example.invalid/source" },
                { "type": "text", "text": "🧪🧪🧪🧪🧪🧪" },
                { "type": "text", "text": "tail" },
                { "type": "text", "text": "final" }
            ],
            "isError": false, "meta": { "existing": true }, "value": 42,
        }))?;
        let unchanged = limit(result.clone(), 6);
        assert_eq!(unchanged.content.len(), 4);
        assert_eq!(unchanged.meta, Some(json!({"existing": true})));
        let bounded = limit(result, 3);
        assert_eq!(bounded.content.len(), 2);
        assert_eq!(bounded.content.first().map(|block| block.kind.as_str()), Some("image"));
        assert!(
            bounded
                .content
                .get(1)
                .and_then(text)
                .is_some_and(|value| value.contains("estimated tokens"))
        );
        assert_eq!(
            bounded.meta,
            Some(json!({
                "existing": true, "outputTruncated": {"estimatedTokens": 6, "budget": 3}
            }))
        );
        assert_eq!(bounded.value, Some(json!(42)));
        Ok(())
    }
}
