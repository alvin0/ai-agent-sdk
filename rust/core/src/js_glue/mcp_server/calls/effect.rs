use super::{Js, JsResult, promise};
use crate::js_glue::callback::callback_with;

pub(super) fn invoke<J: Js>(
    js: J,
    hooks: &J::Value,
    (owner, method, args): (&J::Value, &str, &[J::Value]),
    signal: &J::Value,
) -> JsResult<J> {
    let runtime = js.call(hooks, "requireMcpServerBridge", &[])?;
    let state = js.record(&[
        ("owner", owner.clone()),
        ("method", js.string(method)),
        ("args", js.array(args)?),
        ("signal", signal.clone()),
    ])?;
    let invoke = callback_with(js, &state, |js, state, _| {
        promise(js, |scope| async move {
            js.opt_call(&js.get(&state, "signal")?, "throwIfAborted", &[])?;
            let owner = js.get(&state, "owner")?;
            let method = js.get(&state, "method")?;
            let method = js.text(&method).unwrap_or_default();
            let args = js.elements(&js.get(&state, "args")?)?;
            let output = scope.wait_result(js.call(&owner, &method, &args)).await?;
            js.set(&state, "output", &output)?;
            Ok(js.null())
        })
    })?;
    let entries = js.array(&[js.array(&[js.string("invokeServerAgent"), invoke])?])?;
    let callbacks = js.new_instance("Map", &[entries])?;
    let pending = js.call(
        &runtime,
        "run",
        &[js.string("serverAgentCallback"), js.null(), callbacks],
    )?;
    let output = callback_with(js, &state, |js, state, _| js.get(&state, "output"))?;
    js.call(&pending, "then", &[output])
}
