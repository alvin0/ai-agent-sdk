//! The MCP server bridge: JSON dispatch and host-callback tasks over the runtime's MCP entry points.

use super::super::{Js, JsResult, Type, callback::callback_with};

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

/// `{ glue, dispatch, run }` over `mcpDispatch`, `mcpTask` and `sdkJsGlue`.
pub(super) fn bridge<J: Js>(js: J, hooks: &J::Value, runtime: J::Value) -> JsResult<J> {
    let state = js.record_static(&[
        ("hooks", hooks.clone()),
        ("dispatch", js.get_static(&runtime, "mcpDispatch")?),
        ("task", js.get_static(&runtime, "mcpTask")?),
    ])?;
    let glue = js.get_static(&runtime, "sdkJsGlue")?;
    let dispatch = callback_with(js, &state, move |js, state, args| {
        let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let json = js.global_value("JSON")?;
        let encoded = js.call_static(&json, "stringify", &[arg(1)])?;
        let text = js.invoke(&js.get_static(&state, "dispatch")?, &js.undefined(), &[arg(0), encoded])?;
        let reply = js.call_static(&json, "parse", &[text])?;
        if js.has(&reply, "Ok")? {
            return js.get_static(&reply, "Ok");
        }
        let message = js.get_static(&js.get_static(&reply, "Err")?, "message")?;
        Err(js.throw(js.construct(&js.global_value("Error")?, &[message])?))
    })?;
    let run = callback_with(js, &state, move |js, state, args| {
        let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let hooks = js.get_static(&state, "hooks")?;
        let host = hook(
            js,
            &hooks,
            "createRustHost",
            &[js.record_static(&[("callbacks", arg(2))])?],
        )?;
        let encoded = js.call_static(&js.global_value("JSON")?, "stringify", &[arg(1)])?;
        let task = js.invoke(
            &js.get_static(&state, "task")?,
            &js.undefined(),
            &[arg(0), encoded, js.get_static(&host, "sync")?],
        )?;
        let rehydrate = js.function(move |[error, _, _]| {
            if js.type_of(&error) == Type::Object && js.has(&error, "mcpFault")? {
                let message = js.get_static(&js.get_static(&error, "mcpFault")?, "message")?;
                return js.construct(&js.global_value("Error")?, &[message]);
            }
            Ok(error)
        })?;
        let settings = js.record_static(&[("rehydrateUnhandledError", rehydrate)])?;
        hook(js, &hooks, "runRustTask", &[task, host, settings])
    })?;
    js.record_static(&[("glue", glue), ("dispatch", dispatch), ("run", run)])
}

pub(super) fn server<J: Js>(js: J, hooks: &J::Value, runtime: J::Value) -> JsResult<J> {
    if js.type_of(&js.get_static(&runtime, "mcpDispatch")?) != Type::Function
        || js.type_of(&js.get_static(&runtime, "mcpTask")?) != Type::Function
    {
        return Ok(js.undefined());
    }
    hook(
        js,
        hooks,
        "expose",
        &[
            runtime.clone(),
            js.get_static(&runtime, "sdkJsGlue")?,
            js.get_static(&runtime, "mcpToolFrame")?,
            js.get_static(&runtime, "mcpToolProject")?,
        ],
    )
}
