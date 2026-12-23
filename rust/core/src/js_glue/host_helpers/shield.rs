//! Control-tool shielding: mode control tools are host protocol, so each interceptor stage passes
//! them through untouched and applies only to application tools.

use super::super::{
    Js, JsResult,
    callback::{bind_callback, callback_with},
    promise::{adopt, promise},
};

const STAGES: [&str; 6] = ["rewritesArguments", "permission", "denied", "before", "around", "after"];

/// Each interceptor's `name` and its defined stages, wrapped.
pub(super) fn shield<J: Js>(js: J, hooks: &J::Value, interceptors: &J::Value) -> JsResult<J> {
    let wrap = bind_callback(js, hooks, move |[hooks, interceptor, _]| {
        let shielded = js.record_static(&[("name", js.get_static(&interceptor, "name")?)])?;
        for stage in STAGES {
            if js.is_undefined(&js.get(&interceptor, stage)?) {
                continue;
            }
            let state = js.record_static(&[
                ("hooks", hooks.clone()),
                ("interceptor", interceptor.clone()),
                ("stage", js.string(stage)),
            ])?;
            let wrapped = callback_with(js, &state, move |js, state, args| staged(js, &state, args))?;
            js.define(&shielded, stage, &wrapped)?;
        }
        Ok(shielded)
    })?;
    js.call_static(interceptors, "map", &[wrap])
}

fn is_control<J: Js>(js: J, state: &J::Value, call: &J::Value) -> JsResult<J, bool> {
    let name = js.get_static(call, "toolName")?;
    Ok(js.truthy(&js.call_static(&js.get_static(state, "hooks")?, "isModeControl", &[name])?))
}

fn staged<J: Js>(js: J, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
    let stage = js.text(&js.get_static(state, "stage")?).unwrap_or_default();
    let interceptor = js.get_static(state, "interceptor")?;
    let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
    let call = arg(0);
    match stage.as_str() {
        "rewritesArguments" => {
            if is_control(js, state, &call)? {
                return Ok(js.boolean(false));
            }
            js.call_static(&interceptor, "rewritesArguments", &[call])
        }
        "permission" => adopt(js, || {
            if is_control(js, state, &call)? {
                return js.object();
            }
            js.call_static(&interceptor, "permission", &[call.clone(), arg(1)])
        }),
        "denied" => {
            let state = state.clone();
            let (reason, by) = (arg(1), arg(2));
            promise(js, move |scope| async move {
                if !is_control(js, &state, &call)? {
                    scope
                        .wait_result(js.call_static(&interceptor, "denied", &[call, reason, by]))
                        .await?;
                }
                Ok(js.undefined())
            })
        }
        _ => {
            let forwarded = if stage == "after" {
                vec![call.clone(), arg(1), arg(2)]
            } else {
                vec![call.clone(), arg(1)]
            };
            if is_control(js, state, &call)? {
                let next = forwarded.last().cloned().unwrap_or_else(|| js.undefined());
                return js.invoke(&next, &js.undefined(), &[]);
            }
            js.call(&interceptor, &stage, &forwarded)
        }
    }
}
