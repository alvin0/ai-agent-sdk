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

use crate::run_engine::agent::options::drive::rules;

/// The host copies the slots and asks once which rules apply.
pub(super) fn owner_rules<J: Js>(js: J) -> JsResult<J> {
    js.entry("session.rules", |js, [kinds, ..]| {
        Ok(js.number(f64::from(rules(&js.text(&kinds).unwrap_or_default()))))
    })
}
