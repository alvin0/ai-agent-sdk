use crate::{
    js_glue::{Js, JsResult},
    provider_http::policy::installed::Installed,
};
use serde_json::Value;

fn read<J: Js>(js: J, value: &J::Value) -> JsResult<J, Value> {
    serde_json::from_str(&js.text(value).unwrap_or_default())
        .map_err(|_| js.error("TypeError", "Invalid installed provider packet"))
}

pub(super) fn compile<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let (plan, snapshot) = match Installed::compile(&read(js, input)?) {
        Ok(result) => result,
        Err(_) => return Ok(js.undefined()), // original admission produces the precise first error
    };
    // The GC owns the closure. Only immutable Rust data outlives this entry,
    // never callback handles, credential values, or an in-progress request.
    let admit = js.function(move |[packet, prior, _]| {
        let value = read(js, &packet)?;
        let reply = if js.is_undefined(&prior) {
            plan.public(&value)
        } else {
            plan.finish(read(js, &prior)?, &value)
        };
        Ok(js.string(&match reply {
            Ok(value) => value.to_string(),
            Err(error) => format!("!{}", error.task_value()),
        }))
    })?;
    js.array(&[js.string(&snapshot.to_string()), admit])
}
