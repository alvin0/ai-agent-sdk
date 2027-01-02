//! Construct the bounded summary replay from checked message blocks.
use crate::{
    js_json_utf16,
    memory::compaction_windows::{Cut, normalized, replay_window},
    model::{ContentBlock, ExtraFields, Message},
    run_engine::{Fault, wire::WireFault},
};
use serde::Serialize;
use serde_json::{Value, json};

/// Content that can be replayed as-is, recursed into, or replaced by a description.
pub(crate) enum Projection {
    Text,
    Reasoning,
    Image,
    Document,
    Arguments,
    Children,
    Native,
    Unsupported,
}

impl Projection {
    pub(crate) fn for_block(kind: &str) -> Self {
        match kind {
            "text" => Self::Text,
            "reasoning" => Self::Reasoning,
            "image" => Self::Image,
            "document" => Self::Document,
            "tool-call" => Self::Arguments,
            "tool-result" => Self::Children,
            "native-tool-call" => Self::Native,
            _ => Self::Unsupported,
        }
    }

    pub(crate) fn reasoning<T>(empty: bool, read: impl FnOnce() -> T) -> Option<T> {
        (!empty).then(read)
    }

    pub(crate) fn document<T>(filename: Option<T>, source: impl FnOnce() -> T) -> T {
        filename.unwrap_or_else(source)
    }

    pub(crate) fn strip_source(kind: &str) -> bool {
        kind == "model"
    }
}

/// Text fragments stay in the caller's string representation until concatenation.
pub(crate) enum Description<T> {
    Reasoning(T),
    Image(T),
    Document(T),
    Native(T, Option<T>, Option<T>),
    Unsupported(T),
}

impl<T> Description<T> {
    pub(crate) fn parts(self, text: impl Fn(&str) -> T) -> Vec<T> {
        match self {
            Self::Reasoning(value) => vec![text("[Reasoning summary] "), value],
            Self::Image(kind) => vec![text("[Image input: "), kind, text("]")],
            Self::Document(label) => vec![text("[Document input: "), label, text("]")],
            Self::Native(name, status, args) => vec![
                text("[Native tool "),
                name,
                text(" ("),
                status.unwrap_or_else(|| text("unknown")),
                text(")] "),
                args.unwrap_or_else(|| text("{}")),
            ],
            Self::Unsupported(json) => vec![text("[Unsupported content block: "), json, text("]")],
        }
    }
}

pub(super) struct Replay {
    max: f64,
    remaining: f64,
}

impl Replay {
    pub(super) fn new(max: u64, remaining: u64) -> Self {
        Self {
            max: normalized(super::option_number(max)),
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
        let describe = |item: Description<String>| item.parts(str::to_owned).concat();
        let text = match Projection::for_block(&block.kind) {
            Projection::Text => label("text").to_owned(),
            Projection::Reasoning => {
                let Some(text) = Projection::reasoning(label("text").is_empty(), || label("text").to_owned()) else {
                    return Ok(None);
                };
                describe(Description::Reasoning(text))
            }
            Projection::Image => describe(Description::Image(media_kind(fields).to_owned())),
            Projection::Document => {
                let filename = fields.get("filename").and_then(Value::as_str);
                describe(Description::Document(
                    Projection::document(filename, || media_kind(fields)).to_owned(),
                ))
            }
            Projection::Arguments => {
                let mut output = block.clone();
                output
                    .fields
                    .insert("arguments".into(), json!(self.window(1.0, label("arguments"))?));
                return Ok(Some(output));
            }
            Projection::Children => return self.tool_result(block).map(Some),
            Projection::Native => describe(Description::Native(
                label("name").to_owned(),
                fields.get("status").and_then(Value::as_str).map(str::to_owned),
                fields
                    .get("arguments")
                    .filter(|v| !v.is_null())
                    .map(embedded_json)
                    .transpose()?,
            )),
            Projection::Unsupported => describe(Description::Unsupported(embedded_json(block)?)),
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
        let window = replay_window(self.max, self.remaining, kind, length).map_err(|_| invalid())?;
        self.remaining -= window.debit().unwrap_or_default();
        match window.cut() {
            Cut::Keep => Ok(text.to_owned()),
            Cut::Replace(value) => Ok(value.to_owned()),
            Cut::Slice { head, suffix } => {
                let mut result = js_json_utf16::truncate(text, width(head)?);
                if let Some((marker, tail)) = suffix {
                    let units = js_json_utf16::units(text);
                    let end = units.get(units.len().saturating_sub(width(tail)?)..).ok_or(invalid())?;
                    result.push_str(marker);
                    result.push_str(&js_json_utf16::from_units(end.iter().copied()));
                }
                Ok(result)
            }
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
