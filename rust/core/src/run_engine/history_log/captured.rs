//! Detached journal. Validate against borrowed input, retaining only the
//! compact text fields or an encoded mixed entry until the journal is used.
mod ordinary;
mod text;
use super::identifiers::Kind;
use super::order::{Order, Shapes};
use super::{Fault, HistoryEvent, HistoryLog, LimitsInput, Pending, WireFault};
use crate::model::{ContentBlock, ExtraFields, Message};
use crate::run_engine::history_surface::Sequence;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub(in crate::run_engine) struct Journal {
    pub(in crate::run_engine) log: Box<HistoryLog>,
    pub(in crate::run_engine) inspected: crate::run_engine::lifecycle_hooks::prompts::Inspections,
    prefix: Prefix,
}

#[derive(Default)]
struct Prefix {
    rows: Vec<Record>,
    visible: Vec<Sequence>,
    ids: HashSet<(Kind, Arc<str>)>,
    bytes: u64,
}

enum Record {
    Text(Text),
    Encoded { packet: String, bytes: u64 },
}

impl Record {
    fn expand(
        self,
        shapes: &mut Shapes,
        text_orders: &mut HashMap<text::Order, Order>,
    ) -> Result<(Pending, Order), WireFault> {
        match self {
            Self::Text(text) => {
                let order = text_orders.entry(text.order).or_insert_with(|| text.order.layout());
                Ok((text.expand(), order.clone()))
            }
            Self::Encoded { packet, bytes } => {
                let (event, order) = shapes.promoted(&packet)?;
                Ok((Pending { event, bytes }, order))
            }
        }
    }
}

struct Text {
    id: Arc<str>,
    text: String,
    order: text::Order,
    bytes: u64,
}

impl Journal {
    pub(in crate::run_engine) fn new(limits: LimitsInput) -> Result<Self, Fault> {
        Ok(Self {
            log: Box::new(HistoryLog::new(limits)?),
            inspected: Default::default(),
            prefix: Prefix::default(),
        })
    }

    pub(in crate::run_engine) fn next_sequence(&self) -> usize {
        self.prefix.rows.len() + 1
    }

    pub(in crate::run_engine) fn capture(&mut self, input: &str, facts: u32, arrays: u32) -> Option<u64> {
        if facts != 0 || self.log.drops_images() || !self.log.entries.rows().is_empty() {
            return None;
        }
        let bytes = u64::try_from(input.len()).ok()?;
        let prefix = &mut self.prefix;
        let limits = &self.log.limits;
        let seq = prefix.rows.len().checked_add(1)?;
        let total = prefix.bytes.checked_add(bytes)?;
        if bytes > limits.entry_bytes || total > limits.bytes || u64::try_from(seq).ok()? > limits.entries {
            return None;
        }
        // A compact text row has exactly one array. Serde can otherwise
        // accept an array in place of a struct.
        let encoded = crate::js_json_utf16::encode(input);
        let sequence = Sequence::checked(u32::try_from(seq).ok()?).ok()?;
        let (record, projects) = if arrays == 1
            && let Some(text) = decode(&encoded, seq, bytes)
        {
            if !prefix.ids.insert((Kind::Message, text.id.clone())) {
                return None;
            }
            (Record::Text(text), true)
        } else {
            let projects = ordinary::admit(&encoded, seq, &mut prefix.ids)?;
            (
                Record::Encoded {
                    packet: encoded.into_owned(),
                    bytes,
                },
                projects,
            )
        };
        if projects {
            prefix.visible.push(sequence);
        }
        prefix.rows.push(record);
        prefix.bytes = total;
        Some(total)
    }

    // All compact writes are appends. A publisher holding the entire
    // prefix only needs visible ordinals, never the decoded message bodies.
    pub(in crate::run_engine) fn published_prefix(&self, after: usize) -> Option<&[Sequence]> {
        (after != 0 && after == self.prefix.rows.len()).then_some(&self.prefix.visible)
    }

    pub(in crate::run_engine) fn snapshot(&self) -> Result<String, WireFault> {
        if self.prefix.rows.is_empty() {
            return self.log.encode_full(super::Full::Snapshot);
        }
        let capacity = usize::try_from(self.prefix.bytes)
            .ok()
            .and_then(|n| n.checked_add(self.prefix.rows.len()))
            .and_then(|n| n.checked_add(32))
            .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
        let mut json = Vec::with_capacity(capacity);
        json.extend_from_slice(br#"{"version":1,"entries":["#);
        for (index, row) in self.prefix.rows.iter().enumerate() {
            if index != 0 {
                json.push(b',');
            }
            match row {
                Record::Text(text) => text.write(&mut json, index + 1)?,
                Record::Encoded { packet, .. } => json.extend_from_slice(packet.as_bytes()),
            }
        }
        json.extend_from_slice(b"]}");
        let json = String::from_utf8(json).map_err(|_| WireFault::Run(Fault::InvalidHistorySnapshot))?;
        Ok(crate::js_json_utf16::decode_with(json, true))
    }

    pub(in crate::run_engine) fn promote(&mut self) -> Result<(), WireFault> {
        if self.prefix.rows.is_empty() {
            return Ok(());
        }
        let Prefix { rows, ids, .. } = std::mem::take(&mut self.prefix);
        drop(ids);
        let mut shapes = Shapes::default();
        let mut text_orders = HashMap::new();
        let (pending, orders) = rows
            .into_iter()
            .map(|row| row.expand(&mut shapes, &mut text_orders))
            .collect::<Result<(_, _), _>>()?;
        self.log.commit(pending).map_err(WireFault::Run)?;
        self.log.entries.set_orders(orders);
        Ok(())
    }
}

impl Text {
    fn expand(self) -> Pending {
        let mut extra = ExtraFields::with_capacity(2);
        let source = serde_json::json!({"kind":"user"});
        let id = Value::String(self.id.to_string());
        if self.order.source_first() {
            extra.insert("source".into(), source);
            extra.insert("id".into(), id);
        } else {
            extra.insert("id".into(), id);
            extra.insert("source".into(), source);
        }
        let mut fields = ExtraFields::with_capacity(1);
        fields.insert("text".into(), Value::String(self.text));
        let message = Message {
            role: "user".into(),
            content: vec![ContentBlock {
                kind: "text".into(),
                fields,
            }],
            extra,
        };
        Pending {
            event: HistoryEvent::User {
                message: message.into(),
            },
            bytes: self.bytes,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Entry<'a> {
    seq: usize,
    #[serde(borrow)]
    event: Event<'a>,
    surface_op: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event<'a> {
    kind: &'a str,
    #[serde(borrow)]
    message: Input<'a>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input<'a> {
    #[serde(borrow)]
    id: &'a RawValue,
    role: &'a str,
    #[serde(borrow)]
    source: Source<'a>,
    #[serde(borrow)]
    content: [Block<'a>; 1],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source<'a> {
    kind: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(borrow)]
    text: &'a RawValue,
}

// RawValue already checked JSON syntax. Borrow a plain string without
// running a second JSON parser or allocating a temporary ID.
fn string(token: &RawValue) -> Option<Cow<'_, str>> {
    let value = token.get().strip_prefix('"')?.strip_suffix('"')?;
    if value.contains('\\') {
        return serde_json::from_str(token.get()).ok().map(Cow::Owned);
    }
    Some(Cow::Borrowed(value))
}

fn decode(input: &str, expected: usize, bytes: u64) -> Option<Text> {
    let row: Entry<'_> = serde_json::from_str(input).ok()?;
    let Input {
        id,
        role,
        source,
        content: [block],
    } = row.event.message;
    let [kind, origin, user] = crate::leaf::constants::TEXT_SHAPE;
    if row.seq != expected
        || row.surface_op != "append"
        || row.event.kind != "user"
        || role != user
        || source.kind != origin
        || block.kind != kind
    {
        return None;
    }
    let order = text::Order::new(
        row.event.kind,
        [id.get(), role, source.kind],
        [block.kind, block.text.get()],
    );
    let id = string(id)?;
    if id.trim_matches(crate::history::content::ecmascript_space).is_empty() {
        return None;
    }
    Some(Text {
        id: id.into(),
        text: string(block.text)?.into_owned(),
        order,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::{Journal, LimitsInput};
    use serde_json::json;

    #[test]
    fn rejection_leaves_capacity_sequence_and_identifiers_unchanged() -> Result<(), super::WireFault> {
        let user = |seq: u32, id: &str| {
            json!({"seq":seq,"surfaceOp":"append","event":{"kind":"user",
            "message":{"source":{"kind":"user"},"id":id,"role":"user","content":[{"type":"text","text":"🌳"}]}}})
            .to_string()
        };
        let first = user(1, "one");
        let second = user(2, "two");
        let bytes = (first.len() + second.len()) as u64;
        let mut log = Journal::new(LimitsInput {
            max_entries: Some(3),
            max_entry_bytes: Some(bytes),
            max_bytes: Some(bytes),
        })
        .map_err(super::WireFault::Run)?;
        assert_eq!(log.capture(&first, 0, 1), Some(first.len() as u64));
        assert_eq!(log.capture(&user(2, "one"), 0, 1), None);
        assert_eq!(log.capture(&user(2, "\u{feff}"), 0, 1), None);
        assert_eq!(log.capture(&user(3, "two"), 0, 1), None);
        assert_eq!(log.capture(&second, 0, 1), Some(bytes));
        assert_eq!(log.capture(&user(3, "new"), 0, 1), None);
        log.promote()?;
        assert_eq!(log.log.snapshot().after(0).map(<[_]>::len), Some(2));
        Ok(())
    }

    #[test]
    fn compact_text_retains_only_bodies_and_interns_order_on_promotion() -> Result<(), super::WireFault> {
        let mut journal = Journal::new(LimitsInput {
            max_entries: None,
            max_entry_bytes: None,
            max_bytes: None,
        })
        .map_err(super::WireFault::Run)?;
        let mut total = 0;
        for i in 0..10_000 {
            let row = json!({"seq":i+1,"event":{"kind":"user","message":{
                "id":format!("note-{i}"),"role":"user","source":{"kind":"user"},
                "content":[{"type":"text","text":format!("Finding {i} about the local cache rollout.")}]
            }},"surfaceOp":"append"})
            .to_string();
            total += row.len() as u64;
            assert_eq!(journal.capture(&row, 0, 1), Some(total));
        }
        assert_eq!(total, 2_056_674);
        let retained = journal
            .prefix
            .rows
            .iter()
            .map(|row| match row {
                super::Record::Text(text) => text.text.capacity(),
                super::Record::Encoded { packet, .. } => packet.capacity(),
            })
            .sum::<usize>();
        assert_eq!(retained, 428_890);
        let before = journal.snapshot()?;
        journal.promote()?;
        assert_eq!(journal.snapshot()?, before);
        let mut rows = journal.log.entries.rows().iter();
        let order = rows
            .next()
            .and_then(|r| r.order.as_ref())
            .ok_or(super::WireFault::Run(super::Fault::InvalidHistorySnapshot))?;
        assert!(rows.all(|row| {
            row.order
                .as_ref()
                .is_some_and(|other| std::sync::Arc::ptr_eq(order, other))
        }));
        Ok(())
    }
}
