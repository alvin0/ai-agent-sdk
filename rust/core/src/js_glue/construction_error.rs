//! The support-safe runtime construction error: it carries the failure's codes
//! and frozen copies of its rows, never raw input, exceptions or causes.

use super::{Js, JsResult};

const NAME: &str = "AgentRuntimeConstructionError";
const DEFAULT_PREFLIGHT_CODE: &str = "CAPABILITY_STARTUP_FAILED";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let first = js.get_static(args, "1")?;
    let second = js.get_static(args, "2")?;
    match operation.as_str() {
        "init" => init(js, &first, &second),
        "invalid" => {
            let code = js.get_static(args, "3")?;
            let code = if js.is_undefined(&code) {
                js.string(DEFAULT_PREFLIGHT_CODE)
            } else {
                code
            };
            let conflict = js.get_static(args, "4")?;
            preflight_failure(js, &first, js.record(&[("code", code), ("conflict", conflict)])?)
        }
        "checkAbort" if !js.nullish(&second) && js.truthy(&js.get_static(&second, "aborted")?) => {
            let failure = preflight_failure(js, &first, js.record(&[("aborted", js.boolean(true))])?)?;
            Err(js.throw(failure))
        }
        "checkAbort" => Ok(js.undefined()),
        _ => Err(js.error("TypeError", "Unknown construction error operation")),
    }
}

fn preflight_failure<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let failure = js.call(hooks, "compositionPolicy", &[js.string("preflightFailure"), input])?;
    js.construct(&js.get_static(hooks, NAME)?, &[failure])
}

fn frozen_copy<J: Js>(js: J, source: J::Value) -> JsResult<J> {
    let copy = js.object()?;
    js.spread(&copy, source)?;
    freeze(js, copy)
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn rows<J: Js>(js: J, failure: &J::Value, key: &str, copy: impl Fn(J::Value) -> JsResult<J>) -> JsResult<J> {
    let rows = js.get(failure, key)?;
    let rows = if js.nullish(&rows) {
        Vec::new()
    } else {
        js.elements(&rows)?
    };
    let copies = rows.into_iter().map(copy).collect::<Result<Vec<_>, _>>()?;
    freeze(js, js.array(&copies)?)
}

fn init<J: Js>(js: J, error: &J::Value, failure: &J::Value) -> JsResult<J> {
    js.set_static(error, "name", &js.string(NAME))?;
    for key in ["failureCode", "stage", "reason"] {
        js.set_static(error, key, &js.get_static(failure, key)?)?;
    }
    for key in ["component", "conflict"] {
        let value = js.get_static(failure, key)?;
        if !js.is_undefined(&value) {
            js.set_static(error, key, &frozen_copy(js, value)?)?;
        }
    }
    let cleanup = rows(js, failure, "cleanup", |row| {
        let copy = js.object()?;
        js.spread(&copy, row.clone())?;
        let detail = js.get_static(&row, "error")?;
        if !js.is_undefined(&detail) {
            js.set_static(&copy, "error", &frozen_copy(js, detail)?)?;
        }
        freeze(js, copy)
    })?;
    js.set_static(error, "cleanup", &cleanup)?;
    let aggregate = rows(js, failure, "aggregate", |entry| frozen_copy(js, entry))?;
    js.set_static(error, "aggregate", &aggregate)?;
    Ok(js.undefined())
}
