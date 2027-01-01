//! Bounds of the detached snapshot passed from a program to one child.
use crate::agent_loop::program::ARGUMENT_BYTES;
use serde_json::Value;

const DEPTH: u32 = 64;
const NODES: u32 = 32_768;
const ITEMS: u32 = 16_384;
const FIELDS: u32 = 16_384;

/// The JavaScript adapter also applies these bounds during descriptor capture,
/// before serialization can invoke getters or traverse unbounded objects.
#[cfg(feature = "js-glue")]
pub(crate) fn limits() -> [(&'static str, u32); 6] {
    [
        ("maxBytes", ARGUMENT_BYTES),
        ("maxDepth", DEPTH),
        ("maxNodes", NODES),
        ("maxArrayItems", ITEMS),
        ("maxObjectFields", FIELDS),
        ("maxKeyBytes", ARGUMENT_BYTES),
    ]
}

fn within(count: usize, maximum: u32) -> bool {
    u32::try_from(count).is_ok_and(|n| n <= maximum)
}

fn bounded(value: &Value) -> bool {
    use crate::tool::definition::{SchemaFact, validate_shape};
    validate_shape(value, |fact, count| {
        let max = match fact {
            SchemaFact::Nodes => NODES,
            SchemaFact::Depth => DEPTH,
            SchemaFact::ArrayItems => ITEMS,
            SchemaFact::ObjectFields => FIELDS,
            SchemaFact::KeyBytes | SchemaFact::Bytes => ARGUMENT_BYTES,
        };
        within(count, max).then_some(()).ok_or(())
    })
    .is_ok()
}

fn fits(raw: &str) -> bool {
    // A number expands to at most 32 bytes in ECMAScript spelling.
    within(raw.len(), ARGUMENT_BYTES / 32) || within(crate::run_engine::wire::encoded_bytes(raw), ARGUMENT_BYTES)
}

/// Check a child input built by a native executor.
pub(super) fn accepts(value: &Value) -> bool {
    bounded(value) && fits(&value.to_string())
}

/// Check a validated JSON token from the program port.
pub(super) fn accepts_raw(raw: &str) -> bool {
    // Each level needs at least two delimiters. A shorter argument
    // cannot exhaust the depth, node, collection or byte budget.
    within(raw.len(), DEPTH * 2) || (fits(raw) && serde_json::from_str::<Value>(raw).is_ok_and(|v| bounded(&v)))
}
