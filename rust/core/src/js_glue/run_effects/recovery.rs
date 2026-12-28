//! An exchange between the host and the engine can fail midway. End the run in
//! the engine too, so that the session accepts the next run and can close.
use super::{Js, JsResult};
use crate::js_glue::tool_flow;

pub(super) fn recover<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [host, error, execution] = js.read_slots(args, ["1", "2", "3"])?;
    let first = js.get_static(&host, "failed")?;
    if !js.is_undefined(&first) {
        // The engine has no run to end. Report what went wrong first.
        return Err(js.throw(js.get_static(&first, "cause")?));
    }
    js.set_static(&host, "failed", &js.record_static(&[("cause", error.clone())])?)?;
    abort(js, &host, [error.clone(), execution]).or_else(|second| {
        js.caught(second)?;
        Err(js.throw(error))
    })
}

fn abort<J: Js>(js: J, host: &J::Value, [error, execution]: [J::Value; 2]) -> JsResult<J> {
    let effects = js.get_static(host, "effects")?;
    let failure = tool_flow::ending(js, [js.get_static(&effects, "errors")?, error, execution])?;
    let receipt = js.record_static(&[
        ("stamp", js.call_static(&effects, "stamp", &[])?),
        ("hostFailure", failure),
        (
            "deafSlot",
            js.get_static(&js.get_static(&effects, "marks")?, "deafSlot")?,
        ),
        (
            "callerAborted",
            js.get_static(&js.get_static(&effects, "signal")?, "aborted")?,
        ),
    ])?;
    js.call_static(&js.get_static(host, "session")?, "abort", &[receipt])
}
