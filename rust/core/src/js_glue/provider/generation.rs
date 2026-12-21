pub(super) mod dual;
mod gemini;
mod openai;

use super::values::freeze;
use crate::js_glue::{Js, JsResult, callback::callback_with};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, options: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "geminiAdapter" => gemini::adapter(js, &hooks, &options, false),
        "geminiPlugin" => gemini::plugin(js, &hooks, options),
        "openAiAdapter" => openai::adapter(js, &hooks, &options, false),
        _ => openai::plugin(js, &hooks, options),
    }
}

pub(super) fn default<J: Js>(js: J, value: J::Value, fallback: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    if js.nullish(&value) { fallback() } else { Ok(value) }
}

pub(super) fn routes<J: Js>(js: J, options: &J::Value, id: &J::Value) -> JsResult<J> {
    let routes = default(js, js.get(options, "routes")?, || js.array(from_ref(id)))?;
    freeze(js, crate::js_glue::iterable::collect(js, &routes)?)
}

pub(super) fn legacy<J: Js>(
    js: J,
    (id, display): (J::Value, J::Value),
    routes: J::Value,
    adapter: J::Value,
) -> JsResult<J> {
    let setup = callback_with(js, &js.array(&[routes, adapter])?, |js, state, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        js.call(
            &registrar,
            "registerAdapter",
            &[js.get(&state, "0")?, js.get(&state, "1")?],
        )?;
        Ok(js.undefined())
    })?;
    freeze(
        js,
        js.record(&[("id", id), ("displayName", display), ("setup", setup)])?,
    )
}

fn setup<J: Js>(
    js: J,
    hooks: &J::Value,
    options: J::Value,
    build: fn(J, &J::Value, &J::Value, bool) -> JsResult<J>,
) -> JsResult<J> {
    callback_with(js, &js.array(&[hooks.clone(), options])?, move |js, state, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        let adapter = build(js, &js.get(&state, "0")?, &js.get(&state, "1")?, true)?;
        let remove = js.call(&registrar, "registerAdapter", &[adapter])?;
        callback_with(js, &remove, |js, remove, _| {
            js.invoke(&remove, &js.undefined(), &[])?;
            Ok(js.undefined())
        })
    })
}

fn provider<J: Js>(js: J, hooks: &J::Value, config: J::Value, composed: bool) -> JsResult<J> {
    let key = if composed {
        "createRuntimeHttpProvider"
    } else {
        "createHttpProvider"
    };
    js.call(hooks, key, &[config])
}
