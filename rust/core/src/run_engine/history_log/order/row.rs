use super::{Captured, Ordered, Shape, required};
use crate::run_engine::{
    HistoryEvent,
    history_log::{Row, Write},
    history_surface::{Append, Operation, Replacement},
};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{Error, MapAccess, Visitor},
    ser::SerializeMap,
};
use std::fmt;

#[derive(Deserialize, Clone, Copy, Hash, Eq, PartialEq)]
#[serde(field_identifier, rename_all = "camelCase")]
pub(super) enum Field {
    Seq,
    Event,
    SurfaceOp,
}

#[derive(Deserialize, Hash, Eq, PartialEq)]
#[serde(field_identifier, rename_all = "camelCase")]
pub(super) enum ReplacementField {
    Op,
    From,
    To,
    Targets,
}

struct Op(Operation, Vec<ReplacementField>);
struct ReadOperation;

impl<'de> Visitor<'de> for ReadOperation {
    type Value = Op;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("append or a replacement")
    }
    fn visit_str<E: Error>(self, v: &str) -> Result<Op, E> {
        if v != "append" {
            return Err(E::custom("invalid history operation"));
        }
        Ok(Op(Operation::Append(Append::Append), Vec::new()))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Op, A::Error> {
        let (mut op, mut from, mut to, mut targets) = (None, None, None, None);
        let mut fields = Vec::new();
        while let Some(key) = map.next_key::<ReplacementField>()? {
            super::unique(fields.contains(&key))?;
            match key {
                ReplacementField::Op => op = Some(map.next_value()?),
                ReplacementField::From => from = Some(map.next_value()?),
                ReplacementField::To => to = Some(map.next_value()?),
                ReplacementField::Targets => targets = map.next_value()?,
            }
            fields.push(key);
        }
        Ok(Op(
            Operation::Replace(Replacement {
                op: required(op, "op")?,
                from: required(from, "from")?,
                to: required(to, "to")?,
                targets,
            }),
            fields,
        ))
    }
}
impl<'de> Deserialize<'de> for Op {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(ReadOperation)
    }
}

pub(in crate::run_engine::history_log) type Stored = Packet<true>;
pub(in crate::run_engine::history_log) type HostWrite = Packet<false>;

pub(in crate::run_engine::history_log) struct Packet<const STORED: bool> {
    pub seq: u64,
    pub write: Write<HistoryEvent>,
    pub shape: Shape,
}

struct Read<const STORED: bool>;
impl<'de, const STORED: bool> Visitor<'de> for Read<STORED> {
    type Value = Packet<STORED>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("history entry")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut shape = Shape::default();
        let (mut seq, mut event, mut operation) = (None, None, None);
        while let Some(key) = map.next_key::<Field>()? {
            super::unique(match key {
                Field::Event => event.is_some(),
                Field::Seq => seq.is_some(),
                Field::SurfaceOp => operation.is_some(),
            })?;
            match key {
                Field::Seq if STORED => seq = Some(map.next_value()?),
                Field::Seq => return Err(A::Error::custom("unexpected sequence number")),
                Field::Event => {
                    let item: Captured<HistoryEvent> = map.next_value()?;
                    event = Some(item.value);
                    shape.event = item.keys;
                }
                Field::SurfaceOp => {
                    let Op(value, fields) = map.next_value()?;
                    operation = Some(value);
                    shape.replacement = fields;
                }
            }
            if STORED {
                shape.envelope.push(key);
            }
        }
        let seq = if STORED { required(seq, "seq")? } else { 0 };
        let surface_op = if STORED {
            required(operation, "surfaceOp")?
        } else {
            operation.unwrap_or_default()
        };
        Ok(Packet {
            seq,
            write: Write {
                event: required(event, "event")?,
                surface_op,
            },
            shape,
        })
    }
}
impl<'de, const STORED: bool> Deserialize<'de> for Packet<STORED> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_map(Read::<STORED>)
    }
}

struct Replace<'a>(&'a Replacement, &'a [ReplacementField]);
impl Serialize for Replace<'_> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        let mut map = out.serialize_map(Some(self.1.len()))?;
        for field in self.1 {
            match field {
                ReplacementField::Op => map.serialize_entry("op", &self.0.op)?,
                ReplacementField::From => map.serialize_entry("from", &self.0.from)?,
                ReplacementField::To => map.serialize_entry("to", &self.0.to)?,
                ReplacementField::Targets => map.serialize_entry("targets", &self.0.targets)?,
            }
        }
        map.end()
    }
}

impl Shape {
    pub(in crate::run_engine::history_log) fn write<S: Serializer>(
        &self,
        row: &Row<HistoryEvent>,
        out: S,
    ) -> Result<S::Ok, S::Error> {
        let mut map = out.serialize_map(Some(3))?;
        let fields = if self.envelope.is_empty() {
            &[Field::Seq, Field::Event, Field::SurfaceOp][..]
        } else {
            &self.envelope
        };
        for field in fields {
            match field {
                Field::Seq => map.serialize_entry("seq", &row.seq)?,
                Field::Event => map.serialize_entry("event", &Ordered(&row.event, &self.event))?,
                Field::SurfaceOp => match &row.surface_op {
                    Operation::Append(_) => map.serialize_entry("surfaceOp", "append")?,
                    Operation::Replace(op) => map.serialize_entry("surfaceOp", &Replace(op, &self.replacement))?,
                },
            }
        }
        map.end()
    }
}
