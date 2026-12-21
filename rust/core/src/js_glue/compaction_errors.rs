//! Errors and sizes the compaction model operation reports.

use super::{Js, JsResult};

/// UTF-8 size of a model payload's JSON; a payload with no JSON form is rejected.
pub(in crate::js_glue) fn serialized_bytes<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let json = js.call(&js.global_value("JSON")?, "stringify", &[value])?;
    if js.is_undefined(&json) {
        return Err(js.error("TypeError", "compaction model payload is not JSON serializable"));
    }
    Ok(js.number(js.utf8_bytes(&json).unwrap_or_default()))
}

/// The `MODEL_TIMEOUT` error for a compaction model call past its deadline.
pub(in crate::js_glue) fn model_timeout_error<J: Js>(js: J, timeout_ms: J::Value, cause: J::Value) -> JsResult<J> {
    let message = js.call(
        &js.string("compaction model operation exceeded "),
        "concat",
        &[timeout_ms, js.string("ms")],
    )?;
    let error = if js.is_undefined(&cause) {
        js.new_instance("Error", &[message])?
    } else {
        js.new_instance("Error", &[message, js.record(&[("cause", cause)])?])?
    };
    js.set_static(&error, "code", &js.string("MODEL_TIMEOUT"))?;
    Ok(error)
}
