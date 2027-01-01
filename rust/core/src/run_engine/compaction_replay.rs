//! Construct the bounded summary replay from checked message blocks.
use crate::{
    js_json_utf16,
    memory::plan_compaction_replay,
    model::{ContentBlock, ExtraFields, Message},
    run_engine::{Fault, wire::WireFault},
};
use serde::Serialize;
use serde_json::{Value, json};

const TRUNCATED: &str = "\n…[truncated for compaction]…\n";

pub(super) struct Replay {
    max: f64,
    remaining: f64,
}

impl Replay {
    pub(super) fn new(max: u64, remaining: u64) -> Self {
        Self {
            max: super::option_number(max),
            remaining: super::option_number(remaining),
        }
    }

    pub(super) fn content(&mut self, message: &Message) -> Result<Vec<ContentBlock>, WireFault> {
        message
            .content
            .iter()
            .filter_map(|block| self.block(block).transpose())
            .collect()
    }

    fn block(&mut self, block: &ContentBlock) -> Result<Option<ContentBlock>, WireFault> {
        let fields = &block.fields;
        let label = |key| fields.get(key).and_then(Value::as_str).unwrap_or_default();
        let text = match block.kind.as_str() {
            "text" => label("text").to_owned(),
            "reasoning" if label("text").is_empty() => return Ok(None),
            "reasoning" => format!("[Reasoning summary] {}", label("text")),
            "image" => format!("[Image input: {}]", media_kind(fields)),
            "document" => format!(
                "[Document input: {}]",
                fields
                    .get("filename")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| media_kind(fields)),
            ),
            "tool-call" => {
                let mut output = block.clone();
                output
                    .fields
                    .insert("arguments".into(), json!(self.window(1.0, label("arguments"))?));
                return Ok(Some(output));
            }
            "tool-result" => return self.tool_result(block).map(Some),
            "native-tool-call" => format!(
                "[Native tool {} ({})] {}",
                label("name"),
                fields.get("status").and_then(Value::as_str).unwrap_or("unknown"),
                embedded_json(
                    &fields
                        .get("arguments")
                        .filter(|value| !value.is_null())
                        .cloned()
                        .unwrap_or_else(|| json!({}))
                )?,
            ),
            _ => format!("[Unsupported content block: {}]", embedded_json(block)?),
        };
        self.window(0.0, &text).map(text_block).map(Some)
    }

    fn tool_result(&mut self, block: &ContentBlock) -> Result<ContentBlock, WireFault> {
        let children = block.fields.get("content").and_then(Value::as_array).ok_or(invalid())?;
        let mut content = Vec::with_capacity(children.len());
        for child in children {
            let mut fields = child.as_object().cloned().ok_or(invalid())?;
            let kind = fields
                .remove("type")
                .and_then(|tag| tag.as_str().map(str::to_owned))
                .ok_or(invalid())?;
            if let Some(child) = self.block(&ContentBlock { kind, fields })? {
                content.push(child);
            }
        }
        let mut output = block.clone();
        output.fields.insert(
            "content".into(),
            serde_json::to_value(content).map_err(WireFault::Output)?,
        );
        Ok(output)
    }

    fn window(&mut self, kind: f64, text: &str) -> Result<String, WireFault> {
        let length = js_json_utf16::text_size(text).0;
        let length = f64::from(u32::try_from(length).map_err(|_| invalid())?);
        let plan = plan_compaction_replay(self.max, self.remaining, &[kind, length]).map_err(|_| invalid())?;
        let &[remaining, tag, head, tail] = plan.as_slice() else {
            return Err(invalid());
        };
        self.remaining = remaining;
        match tag {
            0.0 => Ok(text.to_owned()),
            1.0 => Ok(js_json_utf16::truncate(text, width(head)?)),
            2.0 => {
                let units = js_json_utf16::units(text);
                let suffix = width(tail)?;
                let end = units.get(units.len().saturating_sub(suffix)..).ok_or(invalid())?;
                Ok(format!(
                    "{}{TRUNCATED}{}",
                    js_json_utf16::truncate(text, width(head)?),
                    js_json_utf16::from_units(end.iter().copied())
                ))
            }
            3.0 => Ok(r#"{"_compacted":true}"#.into()),
            4.0 => Ok("{}".into()),
            _ => Err(invalid()),
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "validates a bounded whole code-unit count"
)]
fn width(n: f64) -> Result<usize, WireFault> {
    if (0.0..=f64::from(u32::MAX)).contains(&n) && n.fract() == 0.0 {
        Ok(n as usize)
    } else {
        Err(invalid())
    }
}

fn embedded_json(value: &impl Serialize) -> Result<String, WireFault> {
    serde_json::to_string(value)
        .map(js_json_utf16::escape_embedded_json)
        .map_err(WireFault::Output)
}

fn media_kind(fields: &ExtraFields) -> &str {
    fields
        .get("source")
        .and_then(|source| source.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("undefined")
}

pub(super) fn text_block(text: String) -> ContentBlock {
    ContentBlock {
        kind: "text".into(),
        fields: ExtraFields::from_iter([("text".into(), json!(text))]),
    }
}

fn invalid() -> WireFault {
    WireFault::Run(Fault::InvalidHistorySnapshot)
}
