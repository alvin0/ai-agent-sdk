//! Admission of JSON graphs. JavaScript reads the own descriptors in one pass
//! (json-check.ts) and Rust decides on the facts.
use super::{Js, JsResult, Type};
use crate::js_json::graph::flags as flag;

/// The facts that end the pass. After one of them, no further slot is read.
pub(super) const STRUCTURE: u32 = flag::MISSING
    | flag::ACCESSOR
    | flag::HIDDEN
    | flag::SYMBOL_KEY
    | flag::EXTRA_KEYS
    | flag::NON_INDEX_LENGTH
    | flag::EXOTIC
    | flag::BACK_EDGE;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let mode = js.text(&js.get_static(args, "2")?).unwrap_or_default();
    let mut prototype = js.get_static(args, "3")?;
    if mode == "clone" {
        if js.is_undefined(&prototype) || !js.equal(&prototype, &js.global_value("structuredClone")?) {
            return Ok(js.boolean(false));
        }
        match foreign(js, &prototype) {
            Ok(Some(value)) => prototype = value,
            Ok(None) => return Ok(js.boolean(false)),
            Err(error) => {
                js.caught(error)?;
                return Ok(js.boolean(false));
            }
        }
    }
    let facts = facts(js, input, &hooks, &prototype)?;
    Ok(if mode == "facts" {
        js.number(f64::from(facts))
    } else {
        js.boolean(crate::json_graph(0, facts, 0) == 1)
    })
}

/// The union of descriptor facts. A value that a proxy trap throws counts as
/// a missing slot. Plain scalars have no facts and need no call.
pub(super) fn facts<J: Js>(js: J, input: J::Value, hooks: &J::Value, prototype: &J::Value) -> JsResult<J, u32> {
    match js.type_of(&input) {
        Type::Null | Type::Boolean | Type::String => return Ok(0),
        Type::Number if js.numeric(&input).is_some_and(f64::is_finite) => return Ok(0),
        _ => {}
    }
    let stops = js.number(f64::from(STRUCTURE));
    Ok(
        match js.call_static(hooks, "facts", &[input, stops, prototype.clone()]) {
            Ok(facts) => word(js.numeric(&facts)),
            Err(error) => {
                js.caught(error)?;
                flag::MISSING
            }
        },
    )
}

/// The flags of graph_flags.rs. Anything else rejects the graph.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The guard admits whole numbers of 32 bits"
)]
pub(super) fn word(facts: Option<f64>) -> u32 {
    facts
        .filter(|facts| facts.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(facts))
        .map_or(flag::MISSING, |facts| facts as u32)
}

fn foreign<J: Js>(js: J, clone: &J::Value) -> JsResult<J, Option<J::Value>> {
    let object = js.global_value("Object")?;
    let get = js.get_static(&object, "getPrototypeOf")?;
    let copy = js.invoke(clone, &js.undefined(), &[js.object()?])?;
    let proto = js.invoke(&get, &object, &[copy])?;
    Ok((js.type_of(&proto) == Type::Object
        && !js.equal(&proto, &js.get_static(&object, "prototype")?)
        && js.type_of(&js.call_static(&object, "getPrototypeOf", std::slice::from_ref(&proto))?) == Type::Null)
        .then_some(proto))
}
