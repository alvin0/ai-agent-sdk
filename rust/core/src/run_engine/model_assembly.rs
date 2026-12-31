//! Assemble a provider stream into ordered message blocks.
mod labels;
use super::Fault;
use crate::{
    js_text::is_js_whitespace,
    model::{ContentBlock, ExtraFields},
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Blocks {
    arrival: Vec<u64>,
    by_index: HashMap<u64, Block>,
}

struct Block {
    completed: Option<ContentBlock>,
    pending: PendingBlock,
}

enum PendingBlock {
    Text(Text),
    Reasoning(Text),
    ToolCall(ToolCall),
    /// Only the adapter knows how to build a block of this type.
    Other(String),
}

#[derive(Clone, Copy)]
pub(super) enum FinishMode {
    Complete,
    Truncated,
    Interrupted,
    Failed,
}

pub(super) struct Assembly {
    pub(super) blocks: Vec<ContentBlock>,
    pub(super) indexes: Vec<u64>,
    pub(super) replay: Option<Value>,
    pub(super) duplicate_ids: Vec<String>,
}

#[derive(Default)]
struct Text {
    text: String,
    segments: Vec<String>,
    label: Label,
}

#[derive(Default)]
enum Label {
    #[default]
    Unseen,
    Known(Value),
    Mixed,
}

#[derive(Default)]
struct ToolCall {
    id: String,
    name: String,
    arguments: String,
}

impl Blocks {
    fn get(&mut self, index: u64, kind: &str) -> &mut Block {
        self.by_index.entry(index).or_insert_with(|| {
            self.arrival.push(index);
            let pending = match kind {
                "text" => PendingBlock::Text(Text::default()),
                "reasoning" => PendingBlock::Reasoning(Text::default()),
                "tool-call" => PendingBlock::ToolCall(ToolCall::default()),
                other => PendingBlock::Other(other.to_owned()),
            };
            Block {
                completed: None,
                pending,
            }
        })
    }

    pub(super) fn open(&mut self, index: u64, kind: &str) {
        self.get(index, kind);
    }

    pub(super) fn complete(&mut self, index: u64, block: ContentBlock) {
        let slot = self.get(index, &block.kind);
        slot.completed.get_or_insert(block);
        // The first complete block is authoritative. Never retain the
        // redundant pending delta accumulator until model teardown.
        slot.pending = PendingBlock::Other(String::new());
    }

    pub(super) fn text(&mut self, index: u64, (kind, text): (&str, &str), label: Option<&Value>) {
        let block = self.get(index, kind);
        if block.completed.is_some() {
            return;
        }
        match &mut block.pending {
            PendingBlock::Text(pending) => {
                pending.append(text);
                if let Some(label) = label.filter(|label| !label.is_null()) {
                    pending.label = Label::Known(label.clone());
                }
            }
            PendingBlock::Reasoning(pending) => {
                pending.append(text);
                pending.label.observe(label);
            }
            PendingBlock::ToolCall(_) | PendingBlock::Other(_) => {}
        }
    }

    pub(super) fn tool(&mut self, index: u64, (id, name, fragment): (&str, Option<&str>, &str)) {
        let block = self.get(index, "tool-call");
        if block.completed.is_some() {
            return;
        }
        if let PendingBlock::ToolCall(call) = &mut block.pending {
            id.clone_into(&mut call.id);
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                name.clone_into(&mut call.name);
            }
            call.arguments.push_str(fragment);
        }
    }

    /// The type of the first extension block that has no end.
    pub(super) fn unfinished_extension(&self) -> Option<&str> {
        let blocks = self.arrival.iter().filter_map(|index| self.by_index.get(index));
        blocks
            .filter(|block| block.completed.is_none())
            .find_map(|block| match &block.pending {
                PendingBlock::Other(kind) => Some(kind.as_str()),
                _ => None,
            })
    }

    fn text_positions(&self) -> (bool, Option<usize>) {
        let tool_call = self.by_index.values().any(|block| block.kind_is("tool-call"));
        let native = self.arrival.iter().rposition(|index| {
            self.by_index
                .get(index)
                .is_some_and(|block| block.kind_is("native-tool-call"))
        });
        (tool_call, native)
    }

    pub(super) fn finish(self, mode: FinishMode, replay: Option<Value>) -> Result<Assembly, Fault> {
        self.finish_after(mode, replay, |_| false)
    }

    /// `used` finds the call ids that an earlier reply took.
    pub(super) fn finish_after(
        mut self,
        mode: FinishMode,
        replay: Option<Value>,
        used: impl Fn(&str) -> bool,
    ) -> Result<Assembly, Fault> {
        let total = self.arrival.len();
        let (tool_call, native) = if matches!(mode, FinishMode::Complete) {
            (false, None)
        } else {
            self.text_positions()
        };
        let mut tool_calls = ToolCalls::default();
        let mut kept = Vec::with_capacity(total);
        let mut blocks = Vec::with_capacity(total);
        let mut indexes = Vec::with_capacity(total);
        for (position, index) in self.arrival.into_iter().enumerate() {
            let block = self.by_index.remove(&index).ok_or(Fault::InvalidModelOutput)?;
            if matches!(mode, FinishMode::Interrupted) && !block.is_textual() {
                continue;
            }
            let mut block = block.finish(index)?;
            if block.kind == "text" && (tool_call || native.is_some_and(|last| position < last)) {
                block
                    .fields
                    .entry("phase".to_owned())
                    .or_insert_with(|| json!("commentary"));
            }
            let include = match mode {
                FinishMode::Complete | FinishMode::Failed => tool_calls.accept(&block, &used),
                FinishMode::Truncated => block.kind != "tool-call",
                FinishMode::Interrupted => block
                    .fields
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.encode_utf16().any(|unit| !is_js_whitespace(unit))),
            };
            if include {
                kept.push(position);
                indexes.push(index);
                blocks.push(block);
            }
        }
        Ok(Assembly {
            blocks,
            indexes,
            replay: project_replay(replay, mode, total, &kept),
            duplicate_ids: tool_calls.duplicates,
        })
    }
}

impl Assembly {
    pub(super) fn text_phase(&self, index: u64) -> super::TextPhase {
        let position = self.indexes.iter().position(|&seen| seen == index);
        position
            .and_then(|at| self.blocks.get(at))
            .map_or(super::TextPhase::Unknown, super::turn::closing_phase)
    }

    /// A failed reply keeps its calls only if the run could have run all of them.
    pub(super) fn usable_calls(&self) -> bool {
        let mut calls = self.blocks.iter().filter(|block| block.kind == "tool-call");
        calls.all(usable_tool_call)
    }
}

fn usable_tool_call(block: &ContentBlock) -> bool {
    ["id", "name"].iter().all(|field| {
        block
            .fields
            .get(*field)
            .and_then(Value::as_str)
            .is_some_and(|value| value.encode_utf16().any(|unit| !is_js_whitespace(unit)))
    })
}

fn project_replay(mut replay: Option<Value>, mode: FinishMode, total: usize, kept: &[usize]) -> Option<Value> {
    if matches!(mode, FinishMode::Interrupted) {
        return None;
    }
    let Some(blocks) = replay
        .as_mut()
        .and_then(|envelope| envelope.get_mut("blocks"))
        .and_then(Value::as_array_mut)
    else {
        return replay;
    };
    if blocks.len() != total {
        return None;
    }
    if kept.len() != total {
        *blocks = std::mem::take(blocks)
            .into_iter()
            .enumerate()
            .filter_map(|(index, item)| kept.binary_search(&index).is_ok().then_some(item))
            .collect();
    }
    replay
}

#[derive(Default)]
struct ToolCalls {
    ids: HashSet<String>,
    duplicates: Vec<String>,
}

impl ToolCalls {
    fn accept(&mut self, block: &ContentBlock, used: impl Fn(&str) -> bool) -> bool {
        if block.kind != "tool-call" {
            return true;
        }
        let Some(id) = block.fields.get("id").and_then(Value::as_str) else {
            return true;
        };
        let accepted = !used(id) && self.ids.insert(id.to_owned());
        if !accepted {
            self.duplicates.push(id.to_owned());
        }
        accepted
    }
}

impl Label {
    fn observe(&mut self, label: Option<&Value>) {
        match (self, label.filter(|label| !label.is_null())) {
            (target @ Self::Unseen | target @ Self::Known(_), None) => *target = Self::Mixed,
            (target @ Self::Unseen, Some(label)) => *target = Self::Known(label.clone()),
            (target @ Self::Known(_), Some(label)) => {
                if matches!(&*target, Self::Known(previous) if previous != label) {
                    *target = Self::Mixed;
                }
            }
            (Self::Mixed, _) => {}
        }
    }

    fn field(self, key: &str) -> Option<(String, Value)> {
        match self {
            Self::Known(label) => Some((key.to_owned(), label)),
            Self::Unseen | Self::Mixed => None,
        }
    }
}

impl Block {
    fn kind_is(&self, kind: &str) -> bool {
        self.completed.as_ref().map_or_else(
            || match &self.pending {
                PendingBlock::ToolCall(_) => kind == "tool-call",
                PendingBlock::Other(own) => own == kind,
                PendingBlock::Text(_) | PendingBlock::Reasoning(_) => false,
            },
            |block| block.kind == kind,
        )
    }

    fn is_textual(&self) -> bool {
        self.completed.as_ref().map_or_else(
            || matches!(self.pending, PendingBlock::Text(_) | PendingBlock::Reasoning(_)),
            |block| matches!(block.kind.as_str(), "text" | "reasoning"),
        )
    }

    fn finish(self, index: u64) -> Result<ContentBlock, Fault> {
        if let Some(block) = self.completed {
            return Ok(block);
        }
        match self.pending {
            PendingBlock::Text(text) => Ok(text.finish("text", "phase")),
            PendingBlock::Reasoning(text) => Ok(text.finish("reasoning", "kind")),
            PendingBlock::ToolCall(call) => Ok(ContentBlock {
                kind: "tool-call".into(),
                fields: ExtraFields::from_iter([
                    (
                        "id".into(),
                        if call.id.is_empty() {
                            json!(format!("call-{index}"))
                        } else {
                            json!(call.id)
                        },
                    ),
                    ("name".into(), json!(call.name)),
                    ("arguments".into(), json!(call.arguments)),
                ]),
            }),
            PendingBlock::Other(_) => Err(Fault::InvalidModelOutput),
        }
    }
}

impl Text {
    // Bound reallocations while the provider is still streaming. A completed
    // provider block supersedes these segments without ever joining them.
    fn append(&mut self, value: &str) {
        const SEGMENT: usize = 256 * 1024;
        if !self.text.is_empty() && self.text.len().saturating_add(value.len()) > SEGMENT {
            self.segments.push(std::mem::take(&mut self.text));
            self.text.reserve_exact(SEGMENT.max(value.len()));
        }
        self.text.push_str(value);
    }

    fn into_text(self) -> String {
        if self.segments.is_empty() {
            return self.text;
        }
        let mut result = String::with_capacity(self.segments.iter().map(String::len).sum::<usize>() + self.text.len());
        for segment in self.segments {
            result.push_str(&segment);
        }
        result.push_str(&self.text);
        result
    }

    fn finish(mut self, kind: &str, label: &str) -> ContentBlock {
        let key_value = std::mem::take(&mut self.label).field(label);
        let mut fields = ExtraFields::from_iter([("text".into(), Value::String(self.into_text()))]);
        if let Some((key, value)) = key_value {
            fields.insert(key, value);
        }
        ContentBlock {
            kind: kind.into(),
            fields,
        }
    }
}

#[cfg(test)]
mod tests;
