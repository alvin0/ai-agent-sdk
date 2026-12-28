use super::*;

pub(super) fn invalid<J: Js>(js: J) -> JsResult<J> {
    js.record_static(&[
        ("kind", js.string(label("/invalidReplacement/kind"))),
        ("reason", js.string(label("/invalidReplacement/reason"))),
    ])
}

fn replace<J: Js>(js: J, [state, value, _]: [J::Value; 3]) -> JsResult<J> {
    if js.truthy(&js.get_object_static(&state, "finished")?) {
        let call = js.get_object_static(&state, "call")?;
        let parse = js.opt_get_static(&js.get_static(&call, "tool")?, "parse")?;
        if !js.is_undefined(&parse) {
            // int32y tool-hook-callback.ts:26. Detached parser errors are ignored.
            let _ = js.get_static(&parse, "call").and_then(|method| {
                js.invoke(&method, &parse, &[js.get_static(&call, "tool")?, value])
                    .or_else(|e| js.member_failure(&method, "parse.call", e))
            });
        }
    } else {
        let cap = js.get_object_static(&state, "cap")?;
        match js.call_static(&cap, "replace", &[js.get_object_static(&state, "current")?, value]) {
            Ok(next) => {
                js.set_static(&state, "current", &next)?;
                js.set_static(&state, "updated", &next)?;
            }
            Err(_) => js.set_static(&state, "malformed", &js.boolean(true))?,
        }
    }
    Ok(js.undefined())
}

fn enter<J: Js>(js: J, [state, next, _]: [J::Value; 3]) -> JsResult<J> {
    if js.truthy(&js.get_object_static(&state, "malformed")?) {
        return promise(js, invalid(js)?);
    }
    let pending = js.invoke(&next, &js.undefined(), &[js.get_object_static(&state, "updated")?])?;
    js.set_static(&state, "updated", &js.undefined())?;
    Ok(pending)
}

fn finish<J: Js>(js: J, [state, verdict, _]: [J::Value; 3]) -> JsResult<J> {
    js.set_static(&state, "finished", &js.boolean(true))?;
    let verdict = if js.truthy(&js.get_object_static(&state, "malformed")?) {
        named(js, label("/callbacks/replacementVerdict/kind"))?
    } else {
        verdict
    };
    let result = js.record_static(&[("verdict", verdict)])?;
    js.copy_defined(&result, &state, &["updated"])?;
    Ok(result)
}

pub(super) fn before<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let policy = js.get_object_static(state, "callback")?;
    let hook = js.opt_get_static(&policy, "before")?;
    if js.is_undefined(&hook) {
        return Err(js.error("Error", missing("before")));
    }
    let mut call = js.get_object_static(state, "call")?;
    if js.is_undefined(&call) {
        let cap = js.get_object_static(state, "cap")?;
        call = js.call_static(&cap, "context", &[js.get_object_static(state, "current")?])?;
        js.set_static(state, "call", &call)?;
    }
    let rewrites = !js.equal(&js.get_object_static(state, "review")?, &js.boolean(true))
        // int32y tool-hook-callback.ts:17
        && js.truthy(&js.opt_call_labeled(
            &policy,
            ("rewritesArguments", "policy.rewritesArguments"),
            std::slice::from_ref(&call),
        )?);
    if !rewrites {
        return js.call_static(state, "plain", &[hook, call]);
    }
    let method = bind_shared(js, "tool-replace", state, replace)?;
    let methods = js.record_static(&[("replaceArgs", js.call_static(state, "wrap", &[method])?)])?;
    let input = assign(js, &[js.object()?, call, methods])?;
    js.record_static(&[
        ("hook", hook),
        ("input", input),
        ("enter", bind_shared(js, "tool-enter", state, enter)?),
        ("finish", bind_shared(js, "tool-verdict", state, finish)?),
    ])
}
