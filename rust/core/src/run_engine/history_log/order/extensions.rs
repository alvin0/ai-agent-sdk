//! History envelopes are open records. Separate application fields from
//! protocol data only when the compact typed reader encounters an extension.
use super::{Order, Shape, event, row};
use crate::run_engine::history_log::Entry;
use serde::{Serialize, Serializer, de::value::StrDeserializer};
use serde_json::{Error, Value};

#[derive(Default, Eq, PartialEq, Hash)]
pub(super) struct Extensions {
    row: Layout,
    event: Layout,
    operation: Layout,
}

// Keep the original position of each key, but never a second copy of typed data.
#[derive(Default, Eq, PartialEq, Hash)]
struct Layout(Vec<(String, Option<Value>)>);

impl Layout {
    fn take(object: &mut Value, known: impl Fn(&str) -> bool) -> Self {
        let Some(map) = object.as_object_mut() else {
            return Self::default();
        };
        if map.keys().all(|k| known(k)) {
            return Self::default();
        }
        let mut fields = Vec::with_capacity(map.len());
        map.retain(|name, value| {
            let typed = known(name);
            fields.push((name.clone(), (!typed).then(|| value.take())));
            typed
        });
        Self(fields)
    }

    fn restore(&self, target: &mut Value) {
        if self.0.is_empty() {
            return;
        }
        let Some(map) = target.as_object_mut() else { return };
        let mut remaining = std::mem::take(map);
        for (name, extra) in &self.0 {
            if let Some(value) = extra.clone().or_else(|| remaining.remove(name)) {
                map.insert(name.clone(), value);
            }
        }
        map.extend(remaining);
    }
}

fn field<T: serde::de::DeserializeOwned>(key: &str) -> bool {
    T::deserialize(StrDeserializer::<Error>::new(key)).is_ok()
}

impl<const STORED: bool> row::Packet<STORED> {
    pub(in crate::run_engine::history_log) fn extended(mut packet: Value) -> Result<Self, Error> {
        let row = Layout::take(&mut packet, field::<row::Field>);
        let mut extras = Extensions {
            row,
            ..Extensions::default()
        };
        if let Some(data) = packet.get_mut("event") {
            let accepts = event::recognized(data)?;
            extras.event = Layout::take(data, accepts);
        }
        if let Some(data) = packet.get_mut("surfaceOp") {
            extras.operation = Layout::take(data, field::<row::ReplacementField>);
        }
        let mut parsed: Self = serde_json::from_value(packet)?;
        if extras != Extensions::default() {
            parsed.shape.extra = Some(Box::new(extras));
        }
        Ok(parsed)
    }
}

impl Extensions {
    fn restore(&self, row: &mut Value) {
        if let Some(value) = row.get_mut("event") {
            self.event.restore(value);
        }
        if let Some(value) = row.get_mut("surfaceOp") {
            self.operation.restore(value);
        }
        self.row.restore(row);
    }
}

struct OrderedEntry<'a>(&'a Shape, &'a Entry<'a>);

impl Serialize for OrderedEntry<'_> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        self.0.write(self.1, out)
    }
}

pub(in crate::run_engine::history_log) struct Record<'a>(pub Entry<'a>, pub &'a Order);

impl Serialize for Record<'_> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        let Some(order) = self.1 else {
            return self.0.serialize(out);
        };
        let body = OrderedEntry(order, &self.0);
        let Some(extra) = &order.extra else {
            return body.serialize(out);
        };
        let mut row = serde_json::to_value(body).map_err(serde::ser::Error::custom)?;
        extra.restore(&mut row);
        row.serialize(out)
    }
}

// Pruning may invalidate the block layout. Application fields still belong to the row.
pub(in crate::run_engine::history_log) fn pruned(order: &mut Order) {
    if !has_extensions(order) {
        *order = None;
    }
}

pub(in crate::run_engine::history_log) fn has_extensions(order: &Order) -> bool {
    order.as_ref().is_some_and(|shape| shape.extra.is_some())
}
