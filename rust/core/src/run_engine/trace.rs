//! A run's span identities, parentage, and ordered publication are host-independent.
use super::Fault;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    InvokeAgent,
    Chat,
    ExecuteTool,
    Compact,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::InvokeAgent => "invoke_agent",
            Self::Chat => "chat",
            Self::ExecuteTool => "execute_tool",
            Self::Compact => "compact",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub(super) struct TraceId(String);

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub(super) struct SpanId(String);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    trace_id: TraceId,
    span_id: SpanId,
    parent_span_id: Option<SpanId>,
}

// All events in a span share the same three immutable identifiers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SpanRef(Arc<Identity>);

impl Serialize for SpanRef {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl SpanRef {
    pub(super) fn with_parent(mut self, parent: &Self) -> Self {
        Arc::make_mut(&mut self.0).parent_span_id = Some(parent.0.span_id.clone());
        self
    }

    pub(super) fn is_child_of(&self, parent: &Self) -> bool {
        self.0.parent_span_id.as_ref() == Some(&parent.0.span_id)
    }
}

pub(super) struct Trace {
    root: SpanRef,
    next: u64,
    span_seed: Sha256,
}

// Application correlation labels are opaque. Only the generated root span has a prescribed shape.
pub(super) fn label<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(decoder)? {
        serde_json::Value::String(value) => value,
        other => other.to_string(),
    })
}
pub(super) fn optional_label<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Option<String>, D::Error> {
    Ok(
        Option::<serde_json::Value>::deserialize(decoder)?.map(|value| match value {
            serde_json::Value::String(value) => value,
            other => other.to_string(),
        }),
    )
}

impl Trace {
    pub(super) fn admit(trace: String, root: String, parent: Option<String>) -> Result<Self, Fault> {
        Self::new(TraceId(trace), SpanId(root), parent.map(SpanId))
    }

    pub(super) fn new(trace: TraceId, root: SpanId, parent: Option<SpanId>) -> Result<Self, Fault> {
        // An application names its trace and the span around the run in its own way.
        if !well_formed(&root.0, 16) {
            return Err(Fault::InvalidConfig);
        }
        Ok(Self {
            span_seed: Sha256::new()
                .chain_update(b"ai-agent-sdk run span\0")
                .chain_update(trace.0.as_bytes())
                .chain_update(root.0.as_bytes()),
            root: SpanRef(Arc::new(Identity {
                trace_id: trace,
                span_id: root,
                parent_span_id: parent,
            })),
            next: 0,
        })
    }

    pub(super) fn root(&self) -> &SpanRef {
        &self.root
    }

    pub(super) fn child(&mut self, kind: Kind) -> Result<SpanRef, Fault> {
        loop {
            let position = self.next;
            self.next = position.checked_add(1).ok_or(Fault::IdExhausted)?;
            let digest = self
                .span_seed
                .clone()
                .chain_update(position.to_be_bytes())
                .chain_update(kind.name().as_bytes())
                .finalize();
            let mut id = String::with_capacity(16);
            for &byte in digest.iter().take(8) {
                append_hex(&mut id, byte);
            }
            if id != self.root.0.span_id.0 && well_formed(&id, 16) {
                return Ok(SpanRef(Arc::new(Identity {
                    trace_id: self.root.0.trace_id.clone(),
                    span_id: SpanId(id),
                    parent_span_id: Some(self.root.0.span_id.clone()),
                })));
            }
        }
    }
}

fn append_hex(output: &mut String, byte: u8) {
    let digit = |n| char::from(if n < 10 { b'0' + n } else { b'a' + (n - 10) });
    output.push(digit(byte >> 4));
    output.push(digit(byte & 15));
}

fn well_formed(value: &str, width: usize) -> bool {
    value.len() == width && value.bytes().all(|byte| byte.is_ascii_hexdigit()) && value.bytes().any(|byte| byte != b'0')
}

/// The public name of a compaction. The seed is random.
#[cfg(feature = "js-glue")]
pub(crate) fn compaction_id(seed: &str) -> String {
    message_id(b"agent-sdk compaction\0", seed.as_bytes(), 0)
}

/// Deterministic UUID-shaped identity within a randomly seeded run or team.
pub(super) fn message_id(domain: &[u8], seed: &[u8], sequence: u64) -> String {
    let mut bytes: [u8; 32] = Sha256::new()
        .chain_update(domain)
        .chain_update(seed)
        .chain_update(sequence.to_be_bytes())
        .finalize()
        .into();
    let [_, _, _, _, _, _, version, _, variant, ..] = &mut bytes;
    *version = (*version & 0x0f) | 0x40;
    *variant = (*variant & 0x3f) | 0x80;
    let mut id = String::with_capacity(36);
    for (index, byte) in bytes.into_iter().take(16).enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        append_hex(&mut id, byte);
    }
    id
}

#[cfg(test)]
mod tests {
    use super::{Kind, SpanId, Trace, TraceId};
    use std::collections::HashSet;

    #[cfg(feature = "js-glue")]
    #[test]
    fn compactions_have_distinct_version_four_ids() {
        let id = super::compaction_id("first");
        assert_ne!(id, super::compaction_id("second"));
        assert_eq!(id.split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert!(id.bytes().all(|byte| byte == b'-' || byte.is_ascii_hexdigit()));
        assert_eq!(id.as_bytes().get(14), Some(&b'4'));
        assert!(matches!(id.as_bytes().get(19), Some(b'8' | b'9' | b'a' | b'b')));
    }

    #[test]
    fn children_preserve_trace_and_parent_and_do_not_reuse_identities() -> Result<(), crate::run_engine::Fault> {
        let root = SpanId("ef00f1cd20345678".into());
        let trace_id = TraceId("0123456789abcdef0123456789abcdef".into());
        let mut trace = Trace::new(trace_id.clone(), root.clone(), None)?;
        let mut ids = HashSet::new();
        for kind in [Kind::InvokeAgent, Kind::Chat, Kind::ExecuteTool]
            .into_iter()
            .cycle()
            .take(512)
        {
            let child = trace.child(kind)?;
            assert_eq!(child.0.trace_id, trace_id);
            assert_eq!(child.0.parent_span_id.as_ref(), Some(&root));
            assert!(ids.insert(child.0.span_id.0.clone()));
        }
        assert_eq!(trace.root().0.span_id, root);
        Ok(())
    }
}
