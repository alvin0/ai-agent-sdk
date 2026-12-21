//! `ToolStages` construction: the parameter fields, the stage slots, and the three stage
//! functions each bound to this instance.

use super::{Js, JsResult};
use crate::js_glue::callback::bind_callback;

const FIELDS: [&str; 5] = ["host", "call", "trace", "signal", "timeout"];
const BOUND: [&str; 3] = ["awaitStage", "settleStage", "aborted"];

/// `['init', this, host, call, trace, signal, timeout]`.
pub(super) fn init<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let instance = js.get(args, "1")?;
    for (index, field) in FIELDS.iter().enumerate() {
        js.set(&instance, field, &js.get(args, &(index + 2).to_string())?)?;
    }
    js.set(&instance, "authorized", &js.undefined())?;
    js.set(&instance, "result", &js.undefined())?;
    for operation in BOUND {
        let state = js.record(&[
            ("operation", js.string(operation)),
            ("instance", instance.clone()),
            ("hooks", hooks.clone()),
        ])?;
        let bound = bind_callback(js, &state, move |[state, _, _]| {
            let request = js.array(&[js.get(&state, "operation")?, js.get(&state, "instance")?])?;
            super::dispatch(js, &request, js.get(&state, "hooks")?)
        })?;
        js.set(&instance, operation, &bound)?;
    }
    Ok(js.undefined())
}
