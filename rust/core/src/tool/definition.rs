//! Bounds applied to lossless JSON captured from tool definitions.

/// The message of every rejected definition.
pub(crate) const INVALID_TOOL_MESSAGE: &str = "tool definition is invalid";

/// Check one measured schema fact. The host gathers facts in descriptor order
/// and owns the detached, immutable copy.
pub fn schema_bound(kind: u32, observed: f64, maximum: f64) -> bool {
    match kind {
        0 => observed <= maximum,
        1 => (0.0..=9_007_199_254_740_991.0).contains(&observed) && observed.fract() == 0.0 && observed <= maximum,
        _ => false,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum SchemaFact {
    Nodes,
    Depth,
    ArrayItems,
    ObjectFields,
    KeyBytes,
    Bytes,
}

impl SchemaFact {
    const fn from_tag(tag: u32) -> Option<Self> {
        Some(match tag {
            0 => Self::Nodes,
            1 => Self::Depth,
            2 => Self::ArrayItems,
            3 => Self::ObjectFields,
            4 => Self::KeyBytes,
            5 => Self::Bytes,
            _ => return None,
        })
    }

    const fn bound(self) -> (u32, &'static str) {
        use super::limits::{
            SCHEMA_ARRAY_ITEMS, SCHEMA_BYTES, SCHEMA_DEPTH, SCHEMA_FIELDS, SCHEMA_KEY_BYTES, SCHEMA_NODES,
        };

        match self {
            Self::Nodes => (SCHEMA_NODES, "JSON data exceeds its bound"),
            Self::Depth => (SCHEMA_DEPTH, "JSON data exceeds its bound"),
            Self::ArrayItems => (SCHEMA_ARRAY_ITEMS, "JSON array exceeds its bound"),
            Self::ObjectFields => (SCHEMA_FIELDS, "JSON object fields exceed their bound"),
            Self::KeyBytes => (SCHEMA_KEY_BYTES, "JSON object key exceeds its bound"),
            Self::Bytes => (SCHEMA_BYTES, "JSON data exceeds its byte bound"),
        }
    }
}

/// Check an owned schema under the same limits as a captured JavaScript object.
pub(crate) fn validate_schema(schema: &serde_json::Value) -> Result<(), &'static str> {
    use SchemaFact::Bytes;
    fn check(fact: SchemaFact, count: usize) -> Result<(), &'static str> {
        let (max, error) = fact.bound();
        if u32::try_from(count).is_ok_and(|n| n <= max) {
            Ok(())
        } else {
            Err(error)
        }
    }
    validate_shape(schema, check)?;
    if !schema.is_object() {
        return Err("Expected a JSON object");
    }
    check(Bytes, schema.to_string().len())
}

/// Measure a JSON tree without recursive calls. Each caller supplies its own bounds.
pub(crate) fn validate_shape<E>(
    schema: &serde_json::Value,
    check: impl Fn(SchemaFact, usize) -> Result<(), E>,
) -> Result<(), E> {
    use SchemaFact::{ArrayItems, Depth, KeyBytes, Nodes, ObjectFields};
    let mut pending = vec![(schema, 0)];
    let mut nodes = 0;
    while let Some((item, depth)) = pending.pop() {
        nodes += 1;
        check(Nodes, nodes)?;
        check(Depth, depth)?;
        match item {
            serde_json::Value::Array(items) => {
                check(ArrayItems, items.len())?;
                pending.extend(items.iter().map(|child| (child, depth + 1)));
            }
            serde_json::Value::Object(fields) => {
                check(ObjectFields, fields.len())?;
                for (key, child) in fields {
                    check(KeyBytes, key.len())?;
                    pending.push((child, depth + 1));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Host-side safety caps prevent unbounded descriptor enumeration.
pub(super) fn capture() -> serde_json::Value {
    use SchemaFact::{ArrayItems, Bytes, Depth, KeyBytes, Nodes, ObjectFields};
    let bounds = [Nodes, Depth, ArrayItems, ObjectFields, KeyBytes, Bytes].map(|fact| fact.bound().0);
    serde_json::json!({"bounds": bounds})
}

/// Decode the root word in the original twelve-word capture. Each N-API
/// array element requires two host calls. Keep the descriptor budget fixed.
pub fn schema_receipt(input: &[u32]) -> String {
    use serde_json::json;
    const OBJECT: u32 = 1;
    const NULL: u32 = 2;
    const ARRAY: u32 = 4;
    const OUTPUT: u32 = 8;
    const CONTROL: u32 = 16;
    const THROWN: u32 = 32;
    let Ok(mut facts) = <[u32; 12]>::try_from(input) else {
        return schema_facts(input).to_owned();
    };
    let flags = facts[8];
    let object = flags & (OBJECT | NULL | ARRAY) == OBJECT;
    let thrown = flags & THROWN != 0;
    facts[8] = u32::from(!thrown && !object);
    match schema_facts(&facts) {
        "" if thrown => json!({"kind":"rethrow"}),
        "" => json!({"kind":"publish","snapshotOutput": flags & OUTPUT != 0, "markControl": flags & CONTROL != 0}),
        "invalidDefinition" => json!({"kind":"definition"}),
        message => json!({"kind":"schema","message":message}),
    }
    .to_string()
}

/// Check a complete descriptor trace from a tool schema snapshot.
pub fn schema_facts(facts: &[u32]) -> &'static str {
    // The fixed receipt fits in the old six-pair transport budget. Six
    // maxima, a structural observation and root shape precede three words
    // with four descriptor observations each. Tag 9 is schema-only.
    if let [
        kind @ (9 | 10),
        nodes,
        depth,
        items,
        fields,
        keys,
        bytes,
        shape,
        root,
        a,
        b,
        c,
    ] = *facts
    {
        let maxima = [0, nodes, 1, depth, 2, items, 3, fields, 4, keys, 5, bytes];
        let error = check_bounds(&maxima);
        if !error.is_empty() {
            return error;
        }
        if shape != 0 {
            return check_bounds(&[7, shape]);
        }
        if root != 0 {
            return "Expected a JSON object";
        }
        if kind == 9 {
            return "";
        }
        for (index, fact) in [a, b, c].into_iter().flat_map(u32::to_le_bytes).enumerate() {
            // Absent, undefined, callable, true, number, other, accessor.
            let valid = match index {
                0 => fact == 2,
                1..=5 => fact <= 2,
                6 | 7 => matches!(fact, 0 | 1 | 4),
                _ => matches!(fact, 0 | 1 | 3),
            };
            if !valid {
                return "invalidDefinition";
            }
        }
        return "";
    }
    check_bounds(facts)
}

fn check_bounds(facts: &[u32]) -> &'static str {
    let (pairs, []) = facts.as_chunks::<2>() else {
        return "Invalid JSON snapshot facts";
    };
    for &[tag, measured] in pairs {
        if tag == 7 {
            return match measured {
                1 => "JSON arrays must not be sparse",
                2 => "JSON data must not use accessors",
                3 => "JSON number must be finite",
                4 => "JSON data contains an unsupported value",
                5 => "JSON object must be plain",
                6 => "JSON data is cyclic",
                7 => "JSON array exceeds its bound",
                8 => "JSON object fields exceed their bound",
                _ => "Invalid JSON snapshot facts",
            };
        }
        let Some(fact) = SchemaFact::from_tag(tag) else {
            return "Invalid JSON snapshot fact";
        };
        let (maximum, message) = fact.bound();
        if measured > maximum {
            return message;
        }
    }
    ""
}

pub(crate) fn positive_timeout(value: f64) -> bool {
    value > 0.0
}

/// Normalize a positive finite deadline to the JavaScript timer range.
pub fn timeout(value: f64) -> Option<f64> {
    (value.is_finite() && positive_timeout(value)).then(|| value.min(2_147_483_647.0))
}

/// Check numeric configuration that must survive lossless JavaScript transport.
pub fn positive_safe_integer(value: f64) -> bool {
    (1.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0
}

/// A negative result rejects the definition. Zero denotes an absent deadline.
/// JS retains the actual strings and receiver, including lone UTF-16 surrogates.
pub fn admit_tool(name: &str, description: &str, duration: Option<f64>, tokens: Option<f64>) -> f64 {
    fn text(value: &str, bound: u32) -> bool {
        let whitespace = |c: char| u16::try_from(u32::from(c)).is_ok_and(crate::js_text::is_js_whitespace);
        !value.is_empty()
            && u32::try_from(value.len()).is_ok_and(|size| size <= bound)
            && !value.starts_with(whitespace)
            && !value.ends_with(whitespace)
    }
    if !text(name, super::limits::NAME_BYTES)
        || !text(description, super::limits::DESCRIPTION_BYTES)
        || tokens.is_some_and(|n| !positive_safe_integer(n))
    {
        return -1.0;
    }
    duration.map_or(0.0, |n| timeout(n).unwrap_or(-1.0))
}

#[cfg(test)]
mod tests {
    use super::schema_facts;

    #[test]
    fn capture_preserves_fault_precedence_and_publishes_only_admitted_tools() {
        let mut facts = [0; 12];
        facts[0] = 10;
        facts[8] = 1 | 8 | 16;
        let receipt = |words: &[u32]| {
            serde_json::from_str::<serde_json::Value>(&super::schema_receipt(words)).unwrap_or_default()
        };
        assert_eq!(receipt(&facts).get("kind"), Some(&serde_json::json!("definition")));
        facts[9] = 2;
        assert_eq!(
            receipt(&facts),
            serde_json::json!({"kind":"publish","snapshotOutput":true,"markControl":true})
        );
        facts[8] |= 4;
        assert_eq!(receipt(&facts).get("kind"), Some(&serde_json::json!("schema")));
        facts[8] = 32;
        assert_eq!(receipt(&facts).get("kind"), Some(&serde_json::json!("rethrow")));
        facts[7] = 2;
        assert_eq!(receipt(&facts).get("kind"), Some(&serde_json::json!("schema")));
    }
    use crate::tool::limits::{
        SCHEMA_ARRAY_ITEMS, SCHEMA_BYTES, SCHEMA_DEPTH, SCHEMA_FIELDS, SCHEMA_KEY_BYTES, SCHEMA_NODES,
    };

    #[test]
    fn fixed_receipt_checks_all_descriptor_bytes_after_the_schema() -> Result<(), &'static str> {
        let mut facts = [10, 1, 0, 0, 0, 0, 2, 0, 0, 2, 0, 0];
        assert_eq!(schema_facts(&facts), "");
        for index in 0..12 {
            let mut invalid = facts;
            *invalid.get_mut(9 + index / 4).ok_or("missing descriptor word")? |= 6 << (8 * (index % 4));
            assert_eq!(schema_facts(&invalid), "invalidDefinition");
        }
        facts[9] = 0;
        facts[7] = 2;
        assert_eq!(schema_facts(&facts), "JSON data must not use accessors");
        facts[1] = SCHEMA_NODES + 1;
        assert_eq!(schema_facts(&facts), "JSON data exceeds its bound");
        Ok(())
    }

    #[test]
    fn descriptor_trace_retains_the_first_exceeded_limit() {
        let limits = [
            (0, SCHEMA_NODES, "JSON data exceeds its bound"),
            (1, SCHEMA_DEPTH, "JSON data exceeds its bound"),
            (2, SCHEMA_ARRAY_ITEMS, "JSON array exceeds its bound"),
            (3, SCHEMA_FIELDS, "JSON object fields exceed their bound"),
            (4, SCHEMA_KEY_BYTES, "JSON object key exceeds its bound"),
            (5, SCHEMA_BYTES, "JSON data exceeds its byte bound"),
        ];
        for (kind, limit, message) in limits {
            for (second_kind, second_limit, second_message) in limits {
                assert_eq!(schema_facts(&[kind, limit, second_kind, second_limit]), "");
                assert_eq!(schema_facts(&[kind, limit + 1, second_kind, second_limit + 1]), message);
                assert_eq!(
                    schema_facts(&[kind, limit, second_kind, second_limit + 1]),
                    second_message
                );
            }
        }
    }

    #[test]
    fn descriptor_observations_follow_structural_bounds() {
        let mut facts = [10, 1, 0, 0, 0, 0, 2, 0, 0, 2, 4 << 16, 3 << 24];
        assert_eq!(schema_facts(&facts), "");
        facts[10] |= 6 << 24;
        assert_eq!(schema_facts(&facts), "invalidDefinition");
        facts[8] = 1;
        assert_eq!(schema_facts(&facts), "Expected a JSON object");
        assert_eq!(schema_facts(&[7, 2]), "JSON data must not use accessors");
        assert_eq!(schema_facts(&[0, u32::MAX, 7, 2]), "JSON data exceeds its bound");
    }

    #[test]
    fn rejects_unknown_or_partial_descriptor_facts() {
        assert_eq!(schema_facts(&[0, 1, 2]), "Invalid JSON snapshot facts");
        assert_eq!(schema_facts(&[6, 1]), "Invalid JSON snapshot fact");
    }
}
