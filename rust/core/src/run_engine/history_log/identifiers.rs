//! Claim history identities at admission, retaining their first occurrence across compaction.
use super::HistoryEvent;
use crate::model::{ContentBlock, ExtraFields, Message};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Kind {
    Message,
    AssistantTool,
    NativeTool,
    ToolCallEvent,
}

impl Kind {
    pub(super) fn from_claim(name: &str) -> Option<Self> {
        match name {
            "message" => Some(Self::Message),
            "tool call" => Some(Self::AssistantTool),
            "native tool" => Some(Self::NativeTool),
            _ => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::AssistantTool => "tool call",
            Self::NativeTool => "native tool",
            Self::ToolCallEvent => "tool-call event",
        }
    }
}

#[derive(Default)]
pub(super) struct HistoryIdentifiers(HashSet<(Kind, String)>);

#[derive(Default)]
pub(super) struct Claims(HashSet<(Kind, String)>);

impl HistoryIdentifiers {
    pub(super) fn scan<'a>(&self, events: impl IntoIterator<Item = &'a HistoryEvent>) -> Result<Claims, String> {
        let mut claims = HashSet::new();
        for event in events {
            if let HistoryEvent::ToolCall { call_id, .. } = event {
                self.claim(Kind::ToolCallEvent, call_id, &mut claims)?;
            } else if let Some(message) = event.message() {
                self.message(message, &mut claims)?;
            }
        }
        Ok(Claims(claims))
    }

    pub(super) fn record(&self, claims: &mut Claims, kind: Kind, id: &str) -> Result<(), String> {
        self.claim(kind, id, &mut claims.0)
    }

    pub(super) fn calls(&self) -> impl Iterator<Item = &String> {
        let calls = self.0.iter().filter(|(kind, _)| *kind == Kind::AssistantTool);
        calls.map(|(_, id)| id)
    }

    pub(super) fn commit(&mut self, accepted: Claims) {
        self.0.extend(accepted.0);
    }

    fn message(&self, message: &Message, claims: &mut HashSet<(Kind, String)>) -> Result<(), String> {
        let id = message
            .extra
            .get("id")
            .and_then(Value::as_str)
            .ok_or("history message id must be a string")?;
        self.claim(Kind::Message, id, claims)?;
        let mut blocks = message.content.iter().map(block).collect::<Vec<_>>();
        while let Some((kind, fields)) = blocks.pop() {
            let identity = match kind {
                "tool-call" => Some(Kind::AssistantTool),
                "native-tool-call" => Some(Kind::NativeTool),
                _ => None,
            };
            if let Some(identity) = identity {
                let id = fields
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{} id must be a string", identity.label()))?;
                self.claim(identity, id, claims)?;
            }
            if kind == "tool-result" || kind == "native-tool-call" {
                blocks.extend(
                    fields
                        .get("content")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(child),
                );
            }
        }
        Ok(())
    }

    fn claim(&self, kind: Kind, id: &str, claims: &mut HashSet<(Kind, String)>) -> Result<(), String> {
        if id.is_empty() {
            return Err(format!("{} id must be non-empty", kind.label()));
        }
        let key = (kind, id.to_owned());
        let seen = self.0.contains(&key) || !claims.insert(key);
        if let Some(prefix) = crate::history::admission::duplicate(kind.label(), seen) {
            return Err(format!("{prefix}{id}'"));
        }
        Ok(())
    }
}

fn block(block: &ContentBlock) -> (&str, &ExtraFields) {
    (&block.kind, &block.fields)
}

fn child(child: &Value) -> Option<(&str, &ExtraFields)> {
    let fields = child.as_object()?;
    Some((fields.get("type")?.as_str()?, fields))
}
