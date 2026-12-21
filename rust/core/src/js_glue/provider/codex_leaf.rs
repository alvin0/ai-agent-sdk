//! The Codex runtime wrappers and leaf policies behind the `codexSurface` bridge operation.

use crate::js_glue::{Js, JsResult, Type, callback::bind_callback, promise::promise};

pub(super) fn dispatch<J: Js>(js: J, [action, inputs, _]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let action = js.text(&action).unwrap_or_default();
    let input = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "policy" => policy(js, [input("0")?, input("1")?, input("2")?, input("3")?], hooks),
        "task" => task(js, &inputs, hooks),
        "effect" => effect(js, [input("0")?, input("1")?, input("2")?], hooks.clone()),
        "redirect" => redirect(js, inputs.clone(), hooks.clone()),
        "refreshCode" => {
            let permanent = js.text(&input("0")?).as_deref() == Some("permanent");
            Ok(js.string(if permanent {
                "CODEX_REAUTH_REQUIRED"
            } else {
                "CODEX_REFRESH_TRANSIENT"
            }))
        }
        "oauthCode" => {
            let mut value = input("0")?;
            if js.nullish(&value) {
                value = js.null();
            }
            optional_policy(js, "oauthCode", value, hooks)
        }
        "oauthError" => optional_policy(js, "oauthError", input("0")?, hooks),
        "refreshRequire" => refresh_require(js, input("0")?, input("1")?, hooks),
        _ => super::codex_media::dispatch(js, &action, &inputs, hooks),
    }
}

/// `custom?.(fault) ?? rehydrate(fault)`, as the endpoint bridge expects it.
fn rehydrator<J: Js>(js: J, custom: J::Value, hooks: &J::Value) -> JsResult<J> {
    let state = js.record(&[("custom", custom), ("hooks", hooks.clone())])?;
    bind_callback(js, &state, move |[state, fault, _]| {
        let custom = js.get(&state, "custom")?;
        if !js.nullish(&custom) {
            let value = js.invoke(&custom, &js.undefined(), std::slice::from_ref(&fault))?;
            if !js.nullish(&value) {
                return Ok(value);
            }
        }
        if js.text(&js.get(&fault, "type")?).as_deref() != Some("CodexRefreshError") {
            return Ok(js.undefined());
        }
        let permanent = js.text(&js.get(&fault, "code")?).as_deref() == Some("CODEX_REAUTH_REQUIRED");
        let kind = js.string(if permanent { "permanent" } else { "transient" });
        let class = js.get(&js.get(&state, "hooks")?, "CodexRefreshError")?;
        js.construct(&class, &[js.get(&fault, "message")?, kind])
    })
}

fn runtime<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    js.call(hooks, "requireCodexRuntime", &[])
}

fn policy<J: Js>(js: J, [operation, input, effects, custom]: [J::Value; 4], hooks: &J::Value) -> JsResult<J> {
    let runtime = runtime(js, hooks)?;
    let operation = js.call(&js.string("codex."), "concat", &[operation])?;
    let rehydrate = rehydrator(js, custom, hooks)?;
    js.call(&runtime, "endpointPolicy", &[operation, input, effects, rehydrate])
}

fn task<J: Js>(js: J, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let runtime = runtime(js, hooks)?;
    let request = js.record(&[("operation", js.get_static(inputs, "0")?)])?;
    js.spread(&request, js.get_static(inputs, "1")?)?;
    let rehydrate = rehydrator(js, js.get_static(inputs, "4")?, hooks)?;
    let args = [
        request,
        js.get_static(inputs, "2")?,
        js.get_static(inputs, "3")?,
        rehydrate,
    ];
    js.call(&runtime, "endpointTask", &args)
}

fn effect<J: Js>(js: J, [name, callback, signal]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let state = js.record(&[("callback", callback)])?;
        let run = bind_callback(js, &state, move |[state, _, effect_signal]| {
            let callback = js.get(&state, "callback")?;
            promise(js, move |scope| async move {
                let pending = js.invoke(&callback, &js.undefined(), &[effect_signal]);
                let result = scope.wait_result(pending).await?;
                js.set(&state, "result", &result)?;
                Ok(js.null())
            })
        })?;
        let entries = js.array(&[js.array(&[name.clone(), run])?])?;
        let host = js.record(&[("callbacks", js.new_instance("Map", &[entries])?)])?;
        let input = js.record(&[("name", name)])?;
        let request = js.array(&[js.string("providerCallback"), input, host, signal])?;
        scope.wait_result(task(js, &request, &hooks)).await?;
        js.get(&state, "result")
    })
}

fn redirect<J: Js>(js: J, inputs: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let response = js.get_static(&inputs, "0")?;
        let facts = js.record(&[
            ("url", js.get_static(&inputs, "1")?),
            ("responseUrl", js.get(&response, "url")?),
            ("type", js.get(&response, "type")?),
            ("redirected", js.get(&response, "redirected")?),
            ("status", js.get(&response, "status")?),
        ])?;
        let rejected = js.call(&hooks, "policy", &[js.string("redirect"), facts])?;
        if !js.truthy(&rejected) {
            return Ok(js.undefined());
        }
        let body = js.get(&response, "body")?;
        if js.type_of(&body) != Type::Null {
            let ignore = js.function(move |_| Ok(js.undefined()))?;
            let cancelled = js.call(&js.call(&body, "cancel", &[])?, "catch", &[ignore])?;
            let teardown = js.get_static(&inputs, "3")?;
            scope
                .wait_result(js.call(&hooks, "waitForSettlement", &[cancelled, teardown]))
                .await?;
        }
        let suffix = js.string(" rejected a redirect before following it");
        let message = js.call(&js.string("Codex "), "concat", &[js.get_static(&inputs, "2")?, suffix])?;
        Err(js.throw(js.new_instance("TypeError", &[message])?))
    })
}

pub(super) fn optional_policy<J: Js>(js: J, operation: &str, input: J::Value, hooks: &J::Value) -> JsResult<J> {
    let value = js.call(hooks, "policy", &[js.string(operation), input])?;
    Ok(if js.nullish(&value) { js.undefined() } else { value })
}

fn refresh_require<J: Js>(js: J, tokens: J::Value, location: J::Value, hooks: &J::Value) -> JsResult<J> {
    let token = bind_callback(js, &tokens, move |[tokens, field, _]| {
        let key = js.text(&field).unwrap_or_default();
        js.get(&tokens, &key)
    })?;
    let effects = js.record(&[("token", token)])?;
    js.call(hooks, "policy", &[js.string("refreshRequire"), location, effects])?;
    Ok(tokens)
}
