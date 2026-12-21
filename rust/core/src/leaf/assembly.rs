mod text_delta;

use crate::{
    io::bridge::policy::{self, Effect, Fault},
    js_json_utf16,
    js_text::is_js_whitespace,
};
use serde_json::{Map, Value, json};
use std::{cell::RefCell, collections::HashMap};

/// Stream assembly owns ordering and partial state. Handles refer to host-owned
/// final blocks and metadata. No state borrow spans a host callback.
#[derive(Default)]
pub struct Assembly {
    state: RefCell<State>,
    text: RefCell<Vec<u16>>,
}

#[derive(Default)]
struct State {
    order: Vec<u64>,
    blocks: HashMap<u64, Partial>,
    usage: Option<u64>,
    finish: Option<u64>,
    replay: Option<u64>,
}

struct Partial {
    kind: String,
    block: Option<u64>,
    text: Vec<u16>,
    arguments: Vec<u16>,
    phase: Option<Value>,
    reasoning: Reasoning,
    tool_id: Option<Value>,
    tool_name: Option<Value>,
}

#[derive(Default)]
enum Reasoning {
    #[default]
    Unseen,
    Label(Value),
    Mixed,
}

impl Reasoning {
    fn observe(&mut self, kind: Value) {
        if kind.is_null() {
            *self = Self::Mixed;
        } else {
            match self {
                Self::Unseen => *self = Self::Label(kind),
                Self::Label(previous) if previous != &kind => *self = Self::Mixed,
                _ => {}
            }
        }
    }
}

impl Partial {
    fn text_label(&self) -> Option<(String, Value)> {
        match (&*self.kind, &self.reasoning) {
            ("text", _) => self.phase.clone().map(|phase| ("phase".into(), phase)),
            (_, Reasoning::Label(kind)) => Some(("kind".into(), kind.clone())),
            _ => None,
        }
    }

    fn new(kind: String) -> Self {
        Self {
            kind,
            block: None,
            text: Vec::new(),
            arguments: Vec::new(),
            phase: None,
            reasoning: Reasoning::Unseen,
            tool_id: None,
            tool_name: None,
        }
    }
}

impl Assembly {
    pub fn binding(
        &self,
        operation: &str,
        input: &str,
        effect: impl FnMut(&str, String) -> Result<String, String>,
    ) -> serde_json::Result<String> {
        policy::binding(
            input,
            |input, host| match operation {
                "appendText" | "textLength" | "text" => {
                    super::stream::accumulate(&mut self.text.borrow_mut(), operation, input)
                }
                _ => self.dispatch(operation, host),
            },
            effect,
        )
    }

    pub fn dispatch(&self, operation: &str, host: &mut Effect<'_>) -> Result<Value, Fault> {
        match operation {
            "push" => self.push(host),
            "blocks" | "replay" => self.assembled(operation, host),
            "usage" => Ok(json!(self.state.borrow().usage)),
            "finish" => Ok(json!(self.state.borrow().finish)),
            "textBlocks" => self.text_blocks(host),
            "interruptedBlocks" => self.interrupted(host),
            "hasToolCalls" => self.has_tool_calls(host),
            _ => Err(Fault::new("TypeError", "Unknown Core block assembler operation")),
        }
    }

    fn has_tool_calls(&self, host: &mut Effect<'_>) -> Result<Value, Fault> {
        for index in self.indexes() {
            if self.kind(index, host)? == "tool-call" {
                return Ok(json!(true));
            }
        }
        Ok(json!(false))
    }

    fn indexes(&self) -> Vec<u64> {
        self.state.borrow().order.clone()
    }

    fn push(&self, host: &mut Effect<'_>) -> Result<Value, Fault> {
        let tag = chunk(host, "type")?;
        let tag = tag.as_str().unwrap_or("undefined");
        match tag {
            "image-delta" | "usage-progress" => {}
            "usage" => {
                let usage = chunk(host, "usage")?.as_u64();
                self.state.borrow_mut().usage = usage;
            }
            "finish" => {
                let reason = chunk(host, "reason")?.as_u64();
                self.state.borrow_mut().finish = reason;
                let replay = chunk(host, "replayState")?.as_u64();
                self.state.borrow_mut().replay = replay;
            }
            "block-start" => {
                let first = chunk(host, "index")?.as_u64().unwrap_or_default();
                if !self.state.borrow().blocks.contains_key(&first) {
                    let index = chunk(host, "index")?.as_u64().unwrap_or_default();
                    let kind = chunk(host, "blockType")?;
                    let mut state = self.state.borrow_mut();
                    state.order.push(index);
                    state
                        .blocks
                        .insert(index, Partial::new(kind.as_str().unwrap_or_default().into()));
                }
            }
            "block-end" | "text-delta" | "reasoning-delta" | "tool-call-delta" => self.append(tag, host)?,
            _ => {
                let description = host("describeChunk", Value::Null)?;
                let description = description.as_str().unwrap_or("undefined");
                return Err(Fault::new(
                    "Error",
                    format!("unreachable variant in BlockAssembler.push: {description}"),
                ));
            }
        }
        Ok(Value::Null)
    }

    fn append(&self, tag: &str, host: &mut Effect<'_>) -> Result<(), Fault> {
        let index = chunk(host, "index")?.as_u64().unwrap_or_default();
        let kind = if tag == "block-end" {
            chunk(host, "blockTypeFromPayload")?
                .as_str()
                .unwrap_or_default()
                .to_owned()
        } else {
            tag.trim_end_matches("-delta").to_owned()
        };
        {
            let mut state = self.state.borrow_mut();
            if let std::collections::hash_map::Entry::Vacant(entry) = state.blocks.entry(index) {
                entry.insert(Partial::new(kind));
                state.order.push(index);
            } else if state.blocks.get(&index).is_some_and(|partial| partial.block.is_some()) {
                return Ok(());
            }
        }
        match tag {
            "block-end" => {
                let block = chunk(host, "block")?.as_u64();
                self.update(index, |partial| partial.block = block)?;
            }
            "tool-call-delta" => {
                let id = chunk(host, "id")?;
                self.update(index, |partial| partial.tool_id = (!id.is_null()).then_some(id))?;
                let present = chunk(host, "name")?;
                if !present.is_null() && chunk(host, "nameLength")?.as_u64().is_some_and(|length| length > 0) {
                    let name = chunk(host, "name")?;
                    self.update(index, |partial| partial.tool_name = (!name.is_null()).then_some(name))?;
                }
                let arguments = chunk(host, "argumentsDelta")?;
                self.update(index, |partial| append_units(&mut partial.arguments, &arguments))?;
            }
            _ => {
                let text = chunk(host, "text")?;
                self.update(index, |partial| append_units(&mut partial.text, &text))?;
                if tag == "reasoning-delta" {
                    let kind = chunk(host, "kind")?;
                    self.update(index, |partial| partial.reasoning.observe(kind))?;
                } else if !chunk(host, "phase")?.is_null() {
                    let phase = chunk(host, "phase")?;
                    self.update(index, |partial| partial.phase = (!phase.is_null()).then_some(phase))?;
                }
            }
        }
        Ok(())
    }

    fn update(&self, index: u64, update: impl FnOnce(&mut Partial)) -> Result<(), Fault> {
        let mut state = self.state.borrow_mut();
        let partial = state.blocks.get_mut(&index).ok_or_else(invalid_state)?;
        update(partial);
        Ok(())
    }

    fn kind(&self, index: u64, host: &mut Effect<'_>) -> Result<String, Fault> {
        let (handle, mut kind) = {
            let state = self.state.borrow();
            let partial = state.blocks.get(&index).ok_or_else(invalid_state)?;
            (partial.block, partial.kind.clone())
        };
        if let Some(handle) = handle
            && let Some(tag) = host("blockTag", json!({ "ref": handle }))?.as_str()
        {
            tag.clone_into(&mut kind);
        }
        Ok(kind)
    }

    fn assemble(&self, index: u64, host: &mut Effect<'_>) -> Result<Value, Fault> {
        let mut result = Map::new();
        let mut synthesized_id = false;
        {
            let state = self.state.borrow();
            let partial = state.blocks.get(&index).ok_or_else(invalid_state)?;
            if let Some(handle) = partial.block {
                return Ok(json!({ "ref": handle }));
            }
            result.insert("type".into(), json!(partial.kind));
            match partial.kind.as_str() {
                "text" | "reasoning" => {
                    result.insert(
                        "text".into(),
                        json!(js_json_utf16::from_units(partial.text.iter().copied())),
                    );
                    result.extend(partial.text_label());
                }
                "tool-call" => {
                    synthesized_id = partial.tool_id.is_none();
                    result.extend(partial.tool_id.iter().cloned().map(|id| ("id".into(), id)));
                    result.insert("name".into(), partial.tool_name.clone().unwrap_or_else(|| json!("")));
                    result.insert(
                        "arguments".into(),
                        json!(js_json_utf16::from_units(partial.arguments.iter().copied())),
                    );
                }
                kind => {
                    return Err(Fault::new(
                        "Error",
                        format!("cannot assemble incomplete block of type \"{kind}\""),
                    ));
                }
            }
        }
        if synthesized_id {
            let index = host("indexString", json!(index))?;
            result.insert(
                "id".into(),
                json!(format!("call-{}", index.as_str().unwrap_or_default())),
            );
        }
        Ok(json!({ "block": result }))
    }

    fn assembled(&self, operation: &str, host: &mut Effect<'_>) -> Result<Value, Fault> {
        let mut all = Vec::new();
        for index in self.indexes() {
            all.push(self.assemble(index, host)?);
        }
        let finish = self.state.borrow().finish;
        let truncate = if let Some(handle) = finish {
            host("finishTag", json!(handle))?.as_str() == Some("max-tokens")
        } else {
            false
        };
        let mut kept = Vec::new();
        for (position, block) in all.iter().enumerate() {
            if !truncate || block_tag(block, host)? != "tool-call" {
                kept.push(position);
            }
        }
        let replay = self.state.borrow().replay;
        let mut projection = json!({ "ref": replay });
        if let Some(replay) = replay
            && let Some(length) = host("replayLength", json!(replay))?.as_u64()
        {
            if length != all.len() as u64 {
                projection = Value::Null;
            } else if kept.len() != all.len() {
                projection = json!({ "ref": replay, "kept": kept });
            }
        }
        if operation == "replay" {
            return Ok(projection);
        }
        Ok(json!(
            kept.into_iter()
                .filter_map(|position| all.get(position))
                .collect::<Vec<_>>()
        ))
    }

    fn text_blocks(&self, host: &mut Effect<'_>) -> Result<Value, Fault> {
        let mut boundary = 0;
        for (position, index) in self.indexes().into_iter().enumerate().rev() {
            if self.kind(index, host)? == "native-tool-call" {
                boundary = position;
                break;
            }
        }
        let mut output = Vec::new();
        for (position, index) in self.indexes().into_iter().enumerate() {
            if self.kind(index, host)? != "text" {
                continue;
            }
            let block = self.assemble(index, host)?;
            if block_tag(&block, host)? == "text" {
                output.push(json!({ "index": index, "block": block, "beforeNativeCall": position < boundary }));
            }
        }
        Ok(json!(output))
    }

    fn interrupted(&self, host: &mut Effect<'_>) -> Result<Value, Fault> {
        let mut candidates = Vec::new();
        for index in self.indexes() {
            if matches!(self.kind(index, host)?.as_str(), "text" | "reasoning") {
                candidates.push(self.assemble(index, host)?);
            }
        }
        let mut output = Vec::new();
        for block in candidates {
            // Keep the original two short-circuit tag reads for provider objects.
            if block_tag(&block, host)? != "text" && block_tag(&block, host)? != "reasoning" {
                continue;
            }
            let text = if block.get("ref").is_some() {
                host("blockText", block.clone())?
            } else {
                block
                    .get("block")
                    .and_then(|block| block.get("text"))
                    .cloned()
                    .unwrap_or_default()
            };
            let units = js_json_utf16::units(text.as_str().unwrap_or_default());
            if units.into_iter().any(|unit| !is_js_whitespace(unit)) {
                output.push(block);
            }
        }
        Ok(json!(output))
    }
}

fn chunk(host: &mut Effect<'_>, field: &str) -> Result<Value, Fault> {
    host("chunk", json!(field))
}

fn append_units(target: &mut Vec<u16>, text: &Value) {
    target.extend(js_json_utf16::units(text.as_str().unwrap_or_default()));
}

fn block_tag(block: &Value, host: &mut Effect<'_>) -> Result<String, Fault> {
    if block.get("ref").is_some() {
        return Ok(host("blockTag", block.clone())?.as_str().unwrap_or_default().into());
    }
    Ok(block
        .get("block")
        .and_then(|block| block.get("type"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .into())
}

fn invalid_state() -> Fault {
    Fault::new("Error", "BlockAssembler invariant violated")
}
