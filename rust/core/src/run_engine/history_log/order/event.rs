//! Read tagged events without serde's internally tagged Content buffer.
//! The discriminator may appear after any payload field.
mod write;
use super::{Captured, Fields, message, required, result, usage};
use crate::{
    model::{Message, UsageCounters},
    run_engine::protocol::{CompactionBackoff, CompactionStatus, CompactionTrigger, HistoryEvent, ToolResult},
};
use serde::{
    Deserialize, Serializer,
    de::{Error, MapAccess},
    ser::SerializeMap,
};

#[derive(Default, Hash, PartialEq, Eq)]
pub(super) struct Layout {
    fields: Vec<Field>,
    message: message::Layout,
    usage: Vec<usage::Counter>,
    result: Option<Box<result::Layout>>,
}

#[derive(Deserialize, Eq, PartialEq, Hash, Clone, Copy)]
#[serde(field_identifier, rename_all = "camelCase")]
enum Field {
    Kind,
    Message,
    Interrupted,
    OmittedImages,
    Usage,
    CallId,
    Name,
    RawArguments,
    Result,
    CompactionId,
    Trigger,
    At,
    OriginalSeq,
    CharsBefore,
    CharsAfter,
    Summary,
    ShadowedSeqs,
    EstimatedTokensBefore,
    EstimatedTokensAfter,
    Provider,
    Model,
    Status,
    ThresholdTokens,
    EstimatedNonCompactableTokens,
    BackoffReason,
    CooldownSteps,
    Error,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    User,
    Assistant,
    ToolCall,
    ToolResult,
    CompactionStart,
    CompactionPrune,
    CompactionSummary,
    CompactionEnd,
}

impl super::Shape {
    pub(in crate::run_engine::history_log) fn text(
        message_first: bool,
        text_first: bool,
        role: usize,
        content: usize,
    ) -> Self {
        let fields = if message_first {
            vec![Field::Message, Field::Kind]
        } else {
            vec![Field::Kind, Field::Message]
        };
        let blocks = if text_first { vec![(0, 1)] } else { Vec::new() };
        let message = message::Layout { role, content, blocks };
        Self {
            event: Layout {
                fields,
                message,
                ..Layout::default()
            },
            ..Self::default()
        }
    }
}

pub(super) fn recognized(data: &serde_json::Value) -> serde_json::Result<impl Fn(&str) -> bool + use<>> {
    let kind = Kind::deserialize(data.get("kind").unwrap_or(&serde_json::Value::Null))?;
    Ok(move |name: &str| {
        let input = serde::de::value::StrDeserializer::<serde_json::Error>::new(name);
        Field::deserialize(input).is_ok_and(|key| kind.accepts(key))
    })
}

impl Kind {
    fn accepts(self, key: Field) -> bool {
        use Field::*;
        if key == Kind {
            return true;
        }
        match self {
            Self::User => key == Message,
            Self::Assistant => matches!(key, Message | Interrupted | OmittedImages | Usage),
            Self::ToolCall => matches!(key, CallId | Name | RawArguments),
            Self::ToolResult => matches!(key, CallId | Message | Result),
            Self::CompactionStart => matches!(key, CompactionId | Trigger | At),
            Self::CompactionPrune => matches!(key, CallId | OriginalSeq | CharsBefore | CharsAfter),
            Self::CompactionSummary => matches!(
                key,
                CompactionId
                    | Summary
                    | ShadowedSeqs
                    | EstimatedTokensBefore
                    | EstimatedTokensAfter
                    | Provider
                    | Model
                    | Usage
            ),
            Self::CompactionEnd => matches!(
                key,
                CompactionId
                    | Status
                    | At
                    | ThresholdTokens
                    | EstimatedNonCompactableTokens
                    | BackoffReason
                    | CooldownSteps
                    | Error
            ),
        }
    }
}

#[derive(Default)]
struct Payload {
    kind: Option<Kind>,
    message: Option<Message>,
    interrupted: Option<bool>,
    omitted: Option<u32>,
    usage: Option<Box<UsageCounters>>,
    call: Option<String>,
    name: Option<String>,
    args: Option<String>,
    result: Option<Box<ToolResult>>,
    compaction: Option<Box<Compaction>>,
}

#[derive(Default)]
struct Compaction {
    id: Option<String>,
    trigger: Option<CompactionTrigger>,
    at: Option<String>,
    seq: Option<u32>,
    before: Option<u32>,
    after: Option<u32>,
    summary: Option<String>,
    shadowed: Option<Vec<u32>>,
    tokens_before: Option<f64>,
    tokens_after: Option<f64>,
    provider: Option<String>,
    model: Option<String>,
    status: Option<CompactionStatus>,
    threshold: Option<f64>,
    non_compactable: Option<f64>,
    backoff: Option<CompactionBackoff>,
    cooldown: Option<u32>,
    error: Option<String>,
}

impl Compaction {
    fn read<'de, A: MapAccess<'de>>(&mut self, field: Field, map: &mut A) -> Result<(), A::Error> {
        match field {
            Field::CompactionId => self.id = Some(map.next_value()?),
            Field::Trigger => self.trigger = Some(map.next_value()?),
            Field::At => self.at = Some(map.next_value()?),
            Field::OriginalSeq => self.seq = Some(map.next_value()?),
            Field::CharsBefore => self.before = Some(map.next_value()?),
            Field::CharsAfter => self.after = Some(map.next_value()?),
            Field::Summary => self.summary = Some(map.next_value()?),
            Field::ShadowedSeqs => self.shadowed = Some(map.next_value()?),
            Field::EstimatedTokensBefore => self.tokens_before = Some(map.next_value()?),
            Field::EstimatedTokensAfter => self.tokens_after = Some(map.next_value()?),
            Field::Provider => self.provider = Some(map.next_value()?),
            Field::Model => self.model = Some(map.next_value()?),
            Field::Status => self.status = Some(map.next_value()?),
            Field::ThresholdTokens => self.threshold = map.next_value()?,
            Field::EstimatedNonCompactableTokens => self.non_compactable = map.next_value()?,
            Field::BackoffReason => self.backoff = map.next_value()?,
            Field::CooldownSteps => self.cooldown = map.next_value()?,
            Field::Error => self.error = map.next_value()?,
            _ => return Err(A::Error::custom("invalid compaction field")),
        }
        Ok(())
    }
}

impl Payload {
    fn finish<E: Error>(self, keys: &Layout) -> Result<HistoryEvent, E> {
        let kind = required(self.kind, "kind")?;
        if !keys.fields.iter().all(|key| kind.accepts(*key)) {
            return Err(E::custom("unexpected history field"));
        }
        use HistoryEvent::*;

        Ok(match kind {
            Kind::User => User {
                message: required(self.message, "message")?.into(),
            },
            Kind::Assistant => Assistant {
                message: required(self.message, "message")?.into(),
                interrupted: self.interrupted,
                omitted_images: self.omitted,
                usage: self.usage,
            },
            Kind::ToolCall => ToolCall {
                call_id: required(self.call, "callId")?,
                name: required(self.name, "name")?,
                raw_arguments: required(self.args, "rawArguments")?,
            },
            Kind::ToolResult => ToolResult {
                undefined_fields: None,
                call_id: required(self.call, "callId")?,
                message: required(self.message, "message")?.into(),
                result: required(self.result, "result")?.into(),
            },
            _ => return self.finish_compaction(kind),
        })
    }

    fn finish_compaction<E: Error>(self, kind: Kind) -> Result<HistoryEvent, E> {
        use HistoryEvent::*;
        let c = self.compaction.ok_or_else(|| E::custom("missing compaction fields"))?;
        Ok(match kind {
            Kind::CompactionStart => CompactionStart {
                compaction_id: required(c.id, "compactionId")?,
                trigger: required(c.trigger, "trigger")?,
                at: required(c.at, "at")?,
            },
            Kind::CompactionPrune => CompactionPrune {
                call_id: required(self.call, "callId")?,
                original_seq: required(c.seq, "originalSeq")?,
                chars_before: required(c.before, "charsBefore")?,
                chars_after: required(c.after, "charsAfter")?,
            },
            Kind::CompactionSummary => CompactionSummary(crate::run_engine::SummaryRecord {
                compaction_id: required(c.id, "compactionId")?,
                summary: required(c.summary, "summary")?,
                shadowed_seqs: required(c.shadowed, "shadowedSeqs")?,
                estimated_tokens_before: required(c.tokens_before, "estimatedTokensBefore")?,
                estimated_tokens_after: required(c.tokens_after, "estimatedTokensAfter")?,
                provider: required(c.provider, "provider")?,
                model: required(c.model, "model")?,
                usage: self.usage,
            }),
            Kind::CompactionEnd => CompactionEnd(crate::run_engine::EndRecord {
                compaction_id: required(c.id, "compactionId")?,
                status: required(c.status, "status")?,
                at: required(c.at, "at")?,
                threshold_tokens: c.threshold,
                estimated_non_compactable_tokens: c.non_compactable,
                backoff_reason: c.backoff,
                cooldown_steps: c.cooldown,
                error: c.error,
            }),
            _ => return Err(E::custom("invalid compaction event")),
        })
    }
}

impl Fields for HistoryEvent {
    type Keys = Layout;
    fn read<'de, A: MapAccess<'de>>(mut map: A) -> Result<Captured<Self>, A::Error> {
        let mut keys = Layout::default();
        let mut p = Payload::default();
        while let Some(field) = map.next_key::<Field>()? {
            super::unique(keys.fields.contains(&field))?;
            match field {
                Field::Kind => p.kind = Some(map.next_value()?),
                Field::Message => {
                    let item: Captured<Message> = map.next_value()?;
                    p.message = Some(item.value);
                    keys.message = item.keys;
                }
                Field::Interrupted => p.interrupted = map.next_value()?,
                Field::OmittedImages => p.omitted = map.next_value()?,
                Field::Usage => {
                    let item: Option<Captured<UsageCounters>> = map.next_value()?;
                    p.usage = Captured::optional(item, &mut keys.usage).map(Box::new);
                }
                Field::CallId => p.call = Some(map.next_value()?),
                Field::Name => p.name = Some(map.next_value()?),
                Field::RawArguments => p.args = Some(map.next_value()?),
                Field::Result => {
                    let item: Captured<ToolResult> = map.next_value()?;
                    keys.result = Some(Box::new(item.keys));
                    p.result = Some(Box::new(item.value));
                }
                _ => p.compaction.get_or_insert_default().read(field, &mut map)?,
            }
            keys.fields.push(field);
        }
        Ok(Captured {
            value: p.finish(&keys)?,
            keys,
        })
    }

    fn write<S: Serializer>(&self, keys: &Layout, out: S) -> Result<S::Ok, S::Error> {
        let mut map = out.serialize_map(Some(keys.fields.len()))?;
        for field in &keys.fields {
            write::write_field(self, *field, keys, &mut super::json::Map(&mut map))?;
        }
        map.end()
    }
}

pub(super) fn write_json(event: &HistoryEvent, keys: &Layout, out: &mut Vec<u8>) -> serde_json::Result<()> {
    for (i, field) in keys.fields.iter().enumerate() {
        if i != 0 {
            out.push(b',');
        }
        write::write_field(event, *field, keys, out)?;
    }
    Ok(())
}
