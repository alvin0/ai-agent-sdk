//! Rules that turn caller options into the facts of a model request.
use super::{Js, JsResult};

/// A request leaves out an empty tool list.
pub(super) fn tools<J: Js>(js: J, list: &J::Value) -> JsResult<J> {
    Ok(if filled(js, list)? {
        list.clone()
    } else {
        js.undefined()
    })
}

fn filled<J: Js>(js: J, list: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.opt_get_static(list, "length")?))
}

/// The tool facts of a run start. A fact that is off stays undefined.
pub(super) fn tool_flags<J: Js>(
    js: J,
    [definition, invocation]: [&J::Value; 2],
) -> JsResult<J, [(&'static str, bool); 3]> {
    let choice = js.get_static(definition, "toolChoice")?;
    let native = js.get_static(definition, "nativeTools")?;
    let native = filled(js, &native)?;
    let validate = js.get_static(invocation, "validateOutput")?;
    Ok([
        ("toolsDisabled", js.equal(&choice, &js.string("none"))),
        ("nativeTools", native),
        ("validateOutput", !js.is_undefined(&validate)),
    ])
}

use crate::run_engine::agent::options::drive::rules;

/// The host copies the slots and asks once which rules apply.
pub(super) fn owner_rules<J: Js>(js: J) -> JsResult<J> {
    js.entry("session.rules", |js, [kinds, ..]| {
        Ok(js.number(f64::from(rules(&js.text(&kinds).unwrap_or_default()))))
    })
}
