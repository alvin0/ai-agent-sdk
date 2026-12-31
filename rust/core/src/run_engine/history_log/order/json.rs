//! Full history exports can write the fixed envelope and field names
//! directly. Dynamic strings, numbers and extensions still go through serde.
use super::{HistoryEvent, Ordered, event, message};
use crate::run_engine::{
    Fault,
    history_log::{HistoryLog, Row},
    history_surface::{Operation, Sequence},
    wire::WireFault,
};
use serde::{Serialize, ser::SerializeMap};
use serde_json::Result;

pub(in crate::run_engine) enum Full<'a> {
    Snapshot,
    View(Option<&'a [Sequence]>),
}

impl HistoryLog {
    pub(in crate::run_engine) fn encode_full(&self, full: Full<'_>) -> std::result::Result<String, WireFault> {
        let mut out = Vec::with_capacity(
            self.encoded_capacity()
                .saturating_add(self.entries.rows().len())
                .saturating_add(48),
        );
        match full {
            Full::Snapshot => out.extend_from_slice(br#"{"version":1,"entries":["#),
            Full::View(_) => out.extend_from_slice(br#"{"rows":["#),
        }
        for (i, row) in self.entries.rows().iter().enumerate() {
            comma(&mut out, i);
            write_row(&mut out, row).map_err(WireFault::Output)?;
        }
        out.push(b']');
        if let Full::View(Some(surface)) = full {
            out.extend_from_slice(br#","surface":"#);
            serde_json::to_writer(&mut out, surface).map_err(WireFault::Output)?;
        }
        out.push(b'}');
        let json = String::from_utf8(out).map_err(|_| WireFault::Run(Fault::InvalidHistorySnapshot))?;
        Ok(crate::js_json_utf16::decode_with(json, true))
    }
}

fn comma(out: &mut Vec<u8>, index: usize) {
    if index != 0 {
        out.push(b',');
    }
}

fn write_row(out: &mut Vec<u8>, row: &Row<HistoryEvent>) -> Result<()> {
    let Some(shape) = &row.order else {
        return serde_json::to_writer(out, row);
    };
    if shape.extra.is_some() || !shape.envelope.is_empty() || !matches!(row.surface_op, Operation::Append(_)) {
        return serde_json::to_writer(out, row);
    }
    out.extend_from_slice(br#"{"seq":"#);
    serde_json::to_writer(&mut *out, &row.seq)?;
    out.extend_from_slice(br#","event":{"#);
    event::write_json(&row.event, &shape.event, out)?;
    out.extend_from_slice(br#"},"surfaceOp":"append"}"#);
    Ok(())
}

// The same event walk serves generic serialization and the full JSON path.
// Only closed protocol field names may bypass escaping.
pub(super) trait Output {
    type Error: serde::ser::Error;
    fn field<T: Serialize + ?Sized>(&mut self, name: &'static str, value: &T) -> std::result::Result<(), Self::Error>;
    fn message(&mut self, m: &crate::model::Message, keys: &message::Layout) -> std::result::Result<(), Self::Error>;
}

pub(super) struct Map<'a, M>(pub &'a mut M);
impl<M: SerializeMap> Output for Map<'_, M> {
    type Error = M::Error;
    fn field<T: Serialize + ?Sized>(&mut self, name: &'static str, value: &T) -> std::result::Result<(), Self::Error> {
        self.0.serialize_entry(name, value)
    }
    fn message(&mut self, m: &crate::model::Message, keys: &message::Layout) -> std::result::Result<(), Self::Error> {
        self.field("message", &Ordered(m, keys))
    }
}

impl Output for Vec<u8> {
    type Error = serde_json::Error;
    fn field<T: Serialize + ?Sized>(&mut self, name: &'static str, value: &T) -> Result<()> {
        self.push(b'"');
        self.extend_from_slice(name.as_bytes());
        self.extend_from_slice(br#"":"#);
        serde_json::to_writer(self, value)
    }
    fn message(&mut self, m: &crate::model::Message, keys: &message::Layout) -> Result<()> {
        self.extend_from_slice(br#""message":{"#);
        let mut extra = m.extra.iter();
        for i in 0..m.extra.len() + 2 {
            comma(self, i);
            if i == keys.role {
                self.field("role", &m.role)?;
            } else if i == keys.content {
                self.extend_from_slice(br#""content":["#);
                blocks(self, &m.content, &keys.blocks)?;
                self.push(b']');
            } else if let Some((k, v)) = extra.next() {
                extension(self, k, v)?;
            }
        }
        self.push(b'}');
        Ok(())
    }
}

fn extension(out: &mut Vec<u8>, key: &str, value: &serde_json::Value) -> Result<()> {
    serde_json::to_writer(&mut *out, key)?;
    out.push(b':');
    serde_json::to_writer(out, value)
}

fn blocks(out: &mut Vec<u8>, blocks: &[crate::model::ContentBlock], positions: &message::Positions) -> Result<()> {
    let mut positions = positions.iter().peekable();
    for (i, block) in blocks.iter().enumerate() {
        comma(out, i);
        if let Some((_, at)) = positions.next_if(|(index, _)| *index == i) {
            serde_json::to_writer(&mut *out, &Ordered(block, at))?;
        } else {
            out.extend_from_slice(br#"{"type":"#);
            serde_json::to_writer(&mut *out, &block.kind)?;
            for (k, v) in &block.fields {
                out.push(b',');
                extension(out, k, v)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}
