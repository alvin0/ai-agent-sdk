//! Tool parameter schemas. JavaScript copies the data and counts it in one
//! pass, because each property would cost a crossing. Rust supplies the
//! limits and the facts that end the pass, and decides which error comes first.

use super::{Js, JsResult, Type, definition::invalid};
use crate::{
    js_glue::descriptor_graph::{STRUCTURE, word},
    js_json::graph::flags as flag,
    tool::{
        definition::schema_facts,
        limits::{SCHEMA_ARRAY_ITEMS, SCHEMA_BYTES, SCHEMA_DEPTH, SCHEMA_FIELDS, SCHEMA_KEY_BYTES, SCHEMA_NODES},
    },
};

const UNSUPPORTED: u32 = flag::UNDEFINED | flag::BIGINT | flag::FUNCTION | flag::SYMBOL;
/// A schema holds JSON data only, so an unusual scalar also ends the pass.
const STOPS: u32 = STRUCTURE | UNSUPPORTED | flag::NON_FINITE;

/// The observation of `schema_facts` for the fact that ended the pass. A pass
/// that ended without a fact went over a limit.
fn observation(facts: u32, ended: bool) -> u32 {
    const TAGS: [(u32, u32); 8] = [
        (flag::MISSING, 1),
        (flag::ACCESSOR, 2),
        (flag::NON_FINITE, 3),
        (UNSUPPORTED, 4),
        (flag::EXOTIC, 5),
        (flag::BACK_EDGE, 6),
        (flag::NON_INDEX_LENGTH, 7),
        (flag::SYMBOL_KEY, 8),
    ];
    if !ended {
        return 0;
    }
    TAGS.into_iter()
        .find_map(|(flags, tag)| (facts & flags != 0).then_some(tag))
        .unwrap_or(9)
}

const LIMITS: [(&str, u32); 6] = [
    ("maxNodes", SCHEMA_NODES),
    ("maxDepth", SCHEMA_DEPTH),
    ("maxArrayItems", SCHEMA_ARRAY_ITEMS),
    ("maxObjectFields", SCHEMA_FIELDS),
    ("maxKeyBytes", SCHEMA_KEY_BYTES),
    ("maxBytes", SCHEMA_BYTES),
];

/// Copy one schema. `limits` replaces the bounds that stop the pass. The
/// fixed bounds always apply. `definition` holds the descriptor facts of a
/// tool and its hooks. These facts come after the schema and before a value
/// that the schema threw.
pub(super) fn capture<J: Js>(
    js: J,
    [input, limits]: [J::Value; 2],
    definition: Option<([u32; 3], &J::Value)>,
    reflection: &J::Value,
) -> JsResult<J> {
    // The limits are arguments. The elements of an array could reach a setter
    // on Array.prototype.
    let mut args = vec![input, js.number(f64::from(STOPS))];
    for (name, bound) in LIMITS {
        args.push(if js.is_undefined(&limits) {
            js.number(f64::from(bound))
        } else {
            js.get_static(&limits, name)?
        });
    }
    let packet = js.elements(&js.call_static(reflection, "capture", &args)?)?;
    let [maxima @ .., found, ended, thrown, copy] = packet.as_slice() else {
        return Err(js.error("TypeError", "Invalid JSON snapshot facts"));
    };
    let thrown = js.truthy(thrown);
    let observed = observation(word(js.numeric(found)), js.truthy(ended));
    let object = thrown || (js.type_of(copy) == Type::Object && !js.is_array(copy)?);
    let (words, hooks) = definition.unzip();
    let [a, b, c] = words.unwrap_or_default();
    let facts: Vec<u32> = std::iter::once(if hooks.is_some() { 10 } else { 9 })
        .chain(maxima.iter().map(|count| saturated(js.numeric(count))))
        .chain([observed, u32::from(!object), a, b, c])
        .collect();
    match (schema_facts(&facts), hooks) {
        ("", _) if thrown => Err(js.throw(copy.clone())),
        ("", _) => Ok(copy.clone()),
        ("invalidDefinition", Some(hooks)) => Err(invalid(js, hooks, None)),
        (message, _) => Err(js.error("TypeError", message)),
    }
}

/// A count is at most the length of an array. A larger one is over each bound.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The conversion saturates at the limits of the type"
)]
fn saturated(count: Option<f64>) -> u32 {
    count.map_or(u32::MAX, |count| count as u32)
}
