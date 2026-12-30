//! Normalize selected history from typed rows. Corrections never write to the durable journal.
use crate::{
    memory::plan_history_tool_pairing,
    model::{ContentBlock, ExtraFields, Message},
};
use serde_json::{Value, json};
use std::{borrow::Cow, collections::HashMap, sync::Arc};

pub(crate) const INTERRUPTION: &str = "Error: the previous tool call was interrupted before a result was recorded";
pub(crate) const SYNTHETIC_PREFIX: &str = "synthetic-tool-result:";

/// Repair missing results and skip orphan replies in a request without changing the source messages.
/// Messages that need no repair retain their shared identity.
pub fn normalize_tool_pairing(messages: &[Arc<Message>]) -> Result<Vec<Arc<Message>>, super::agent::Error> {
    let selected = messages.iter().collect::<Vec<_>>();
    normalize(&selected)
        .map(|items| items.into_iter().map(Cow::into_owned).collect())
        .map_err(|_| super::agent::Error::config("invalid history tool pairing"))
}

const SKIP: u32 = u32::MAX;

#[derive(Debug)]
pub(super) struct Fault;

pub(super) fn tool_source(message: &Message) -> bool {
    message
        .extra
        .get("source")
        .and_then(|source| source.get("kind"))
        .and_then(Value::as_str)
        == Some("tool")
}

pub(super) fn needs_pairing<'a>(messages: impl IntoIterator<Item = &'a Arc<Message>>) -> bool {
    messages
        .into_iter()
        .any(|message| tool_source(message) || message.content.iter().any(|block| block.kind == "tool-call"))
}

pub(super) fn normalize<'a>(messages: &[&'a Arc<Message>]) -> Result<Vec<Cow<'a, Arc<Message>>>, Fault> {
    let program = describe(messages)?;
    let corrections = plan_history_tool_pairing(&program).map_err(|_| Fault)?;
    let (pairs, []) = corrections.as_chunks::<2>() else {
        return Err(Fault);
    };
    let mut gaps = pairs.iter().peekable();
    let mut output = Vec::with_capacity(messages.len());
    for (row, message) in messages.iter().copied().enumerate() {
        let row = count(row)?;
        if gaps.next_if(|pair| **pair == [row, SKIP]).is_some() {
            continue;
        }
        output.push(Cow::Borrowed(message));
        while let Some(&[_, slot]) = gaps.next_if(|pair| pair.first() == Some(&row)) {
            let slot = usize::try_from(slot).map_err(|_| Fault)?;
            let block = message.content.get(slot).ok_or(Fault)?;
            let id = block.fields.get("id").and_then(Value::as_str).ok_or(Fault)?;
            output.push(Cow::Owned(Arc::new(interrupted(message, id)?)));
        }
    }
    Ok(output)
}

fn describe(messages: &[&Arc<Message>]) -> Result<Vec<u32>, Fault> {
    let mut program = Vec::new();
    let mut ids = CallIds::default();
    for (row, message) in messages.iter().enumerate() {
        let source = message.extra.get("source");
        let tool_source = tool_source(message);
        let source_id = if tool_source {
            ids.get(
                source
                    .and_then(|source| source.get("callId"))
                    .and_then(Value::as_str)
                    .ok_or(Fault)?,
            )?
        } else {
            0
        };
        let mut blocks = Vec::new();
        for (slot, block) in message.content.iter().enumerate() {
            let (kind, key) = match block.kind.as_str() {
                "tool-call" => (0, "id"),
                "tool-result" => (1, "toolCallId"),
                _ => continue,
            };
            let id = block.fields.get(key).and_then(Value::as_str).ok_or(Fault)?;
            blocks.extend([kind, ids.get(id)?, count(slot)?]);
        }
        if blocks.is_empty() && !tool_source {
            continue;
        }
        let flags = u32::from(message.role == "assistant") | (u32::from(tool_source) << 1);
        program.extend([count(row)?, flags, source_id, count(blocks.len() / 3)?]);
        program.append(&mut blocks);
    }
    Ok(program)
}

#[derive(Default)]
struct CallIds<'a>(HashMap<&'a str, u32>);

impl<'a> CallIds<'a> {
    fn get(&mut self, id: &'a str) -> Result<u32, Fault> {
        let next = count(self.0.len())?;
        Ok(*self.0.entry(id).or_insert(next))
    }
}

fn count(value: usize) -> Result<u32, Fault> {
    u32::try_from(value).map_err(|_| Fault)
}

fn interrupted(owner: &Message, call_id: &str) -> Result<Message, Fault> {
    let id = owner.extra.get("id").and_then(Value::as_str).ok_or(Fault)?;
    Ok(Message {
        role: "user".into(),
        content: vec![ContentBlock {
            kind: "tool-result".into(),
            fields: ExtraFields::from_iter([
                ("toolCallId".into(), json!(call_id)),
                (
                    "content".into(),
                    json!([{
                        "type": "text",
                        "text": INTERRUPTION
                    }]),
                ),
                ("isError".into(), json!(true)),
            ]),
        }],
        extra: ExtraFields::from_iter([
            ("id".into(), json!(format!("{SYNTHETIC_PREFIX}{id}:{call_id}"))),
            ("source".into(), json!({"kind":"tool","callId":call_id})),
        ]),
    })
}

#[cfg(test)]
mod tests {
    use super::{Arc, Fault, Message, normalize};
    use serde_json::json;
    use std::borrow::Cow;

    #[test]
    fn drops_an_orphan_and_inserts_the_legacy_interruption() -> Result<(), Fault> {
        let parse = |value| serde_json::from_value::<Arc<Message>>(value).map_err(|_| Fault);
        let orphan = parse(json!({
            "role":"user", "id":"orphan", "source":{"kind":"tool","callId":"wrong"},
            "content":[{"type":"tool-result","toolCallId":"wrong"}]
        }))?;
        let call = parse(json!({
            "role":"assistant", "id":"assistant", "source":{"kind":"model"},
            "content":[{"type":"tool-call","id":"call"}]
        }))?;
        let result = normalize(&[&orphan, &call])?;
        assert!(matches!(result.first(), Some(Cow::Borrowed(message)) if std::ptr::eq(*message, &call)));
        assert_eq!(
            result
                .get(1)
                .and_then(|row| row.extra.get("id"))
                .and_then(|value| value.as_str()),
            Some("synthetic-tool-result:assistant:call")
        );
        Ok(())
    }
}
