//! Compare durable snapshots in the same order as canonical JavaScript JSON.
//! Do not depend on serde_json's number spelling or the map backend selected by a codec.
use serde_json::{Map, Number, Value};

fn ordered(fields: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries: Vec<_> = fields.iter().collect();
    entries.sort_unstable_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
    entries
}

/// Compare fields by UTF-16 key order, including the distinction between missing and null.
pub(crate) fn object(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    a.len() == b.len()
        && ordered(a)
            .into_iter()
            .zip(ordered(b))
            .all(|((key, x), (other, y))| key == other && equivalent(x, y))
}

fn number(a: &Number, b: &Number) -> bool {
    match (a.as_f64(), b.as_f64()) {
        // ECMAScript numbers have one canonical string per finite double, with both zeros written as 0.
        (Some(x), Some(y)) => x.partial_cmp(&y) == Some(std::cmp::Ordering::Equal),
        // A Rust store can also carry numbers outside the finite range of a JS host.
        _ => a == b,
    }
}

/// Compare JSON trees by their canonical JavaScript representation. Arrays preserve order.
pub(crate) fn equivalent(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => number(x, y),
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Object(x), Value::Object(y)) => object(x, y),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| equivalent(x, y)),
        _ => false,
    }
}
