//! The standalone Codex endpoints (usage, Images): limits and the authenticated request runner.

use crate::js_glue::{Js, JsResult, callback::bind_callback, promise::promise};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "standaloneLimits" => {
            let options = input("1")?;
            let option = bind_callback(js, &options, move |[options, field, _]| {
                js.get(&options, &js.text(&field).unwrap_or_default())
            })?;
            let effects = js.record(&[("option", option)])?;
            js.call(hooks, "policy", &[js.string("standaloneLimits"), input("0")?, effects])
        }
        "runStandalone" => run(js, inputs.clone(), hooks.clone()),
        _ => super::codex_catalog::dispatch(js, action, inputs, hooks),
    }
}

fn run<J: Js>(js: J, inputs: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let options = js.get_static(&inputs, "0")?;
        let plan = js.object()?;
        js.copy_except(&plan, &options, &["fetch", "auth", "headers", "signal"])?;
        let image = !js.is_undefined(&js.get(&plan, "body")?);
        let state = js.record(&[
            ("fetch", js.get(&options, "fetch")?),
            ("auth", js.get(&options, "auth")?),
            ("settings", js.get(&options, "headers")?),
            ("image", js.boolean(image)),
            ("hooks", hooks.clone()),
            ("ErrorClass", js.get_static(&inputs, "1")?),
        ])?;
        let input = js.record(&[("image", js.boolean(image))])?;
        js.spread(&input, plan)?;
        let host = host(js, &state)?;
        let custom = rehydrate(js, &state)?;
        let signal = js.get(&options, "signal")?;
        let args = [js.string("codexEndpoint"), input, host, signal, custom];
        let result = scope.wait_result(js.call(&hooks, "task", &args)).await?;
        let decode = js.get_static(&inputs, "2")?;
        if js.is_undefined(&decode) {
            Ok(result)
        } else {
            js.invoke(&decode, &js.undefined(), &[result])
        }
    })
}

fn host<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let auth = bind_callback(js, state, move |[state, _, signal]| authenticate(js, state, signal))?;
    let meta = bind_callback(js, state, move |[state, _, _]| {
        let response = js.get(&state, "response")?;
        js.record(&[
            ("type", js.get(&response, "type")?),
            ("responseUrl", js.get(&response, "url")?),
            ("redirected", js.get(&response, "redirected")?),
        ])
    })?;
    let cancel = bind_callback(js, state, move |[state, _, _]| js.get(&state, "cancelled"))?;
    let entry = |key: &str, value: J::Value| js.array(&[js.string(key), value]);
    let entries = js.array(&[
        entry("auth", auth)?,
        entry("responseMeta", meta)?,
        entry("cancel", cancel)?,
    ])?;
    let on_cancel = bind_callback(js, state, move |[state, value, _]| {
        js.set(&state, "cancelled", &value)?;
        Ok(js.undefined())
    })?;
    let fetch = bind_callback(js, state, move |[state, url, init]| {
        dispatch_fetch(js, state, url, init)
    })?;
    js.record(&[
        ("callbacks", js.new_instance("Map", &[entries])?),
        ("preserveResponse", js.boolean(true)),
        (
            "errorDetails",
            js.function(move |[error, _, _]| error_details(js, &error))?,
        ),
        ("onCancelBody", on_cancel),
        ("fetch", fetch),
    ])
}

fn authenticate<J: Js>(js: J, state: J::Value, signal: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let auth = js.get(&state, "auth")?;
        let options = js.object()?;
        js.spread(&options, js.get_static(&auth, "1")?)?;
        js.set(&options, "signal", &signal)?;
        let hooks = js.get(&state, "hooks")?;
        let pending = js.call(&hooks, "getCodexTokens", &[js.get_static(&auth, "0")?, options]);
        let tokens = scope.wait_result(pending).await?;
        let field = bind_callback(js, &tokens, move |[tokens, name, _]| {
            js.get(&tokens, &js.text(&name).unwrap_or_default())
        })?;
        let originator = bind_callback(js, &state, move |[state, _, _]| {
            js.get(&js.get(&state, "settings")?, "originator")
        })?;
        let random = js.function(move |_| js.call(&js.global_value("crypto")?, "randomUUID", &[]))?;
        let effects = js.record(&[("field", field), ("originator", originator), ("randomId", random)])?;
        let image = js.get(&state, "image")?;
        let headers = js.call(&hooks, "policy", &[js.string("standaloneHeaders"), image, effects])?;
        js.set(&state, "headers", &headers)?;
        js.call(&js.global_value("Object")?, "entries", &[headers])
    })
}

fn dispatch_fetch<J: Js>(js: J, state: J::Value, url: J::Value, init: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let body = js.opt_get(&init, "body")?;
        let mut signal = js.opt_get(&init, "signal")?;
        if js.nullish(&signal) {
            signal = js.null();
        }
        let request = js.record(&[
            ("headers", js.get(&state, "headers")?),
            ("signal", signal),
            ("redirect", js.string("manual")),
        ])?;
        if js.is_instance(&body, &js.global_value("Uint8Array")?)? {
            let text = js.call(&js.new_instance("TextDecoder", &[])?, "decode", &[body])?;
            js.define(&request, "method", &js.string("POST"))?;
            js.define(&request, "body", &text)?;
        }
        let fetch = js.get(&state, "fetch")?;
        let response = scope
            .wait_result(js.invoke(&fetch, &js.undefined(), &[url, request]))
            .await?;
        js.set(&state, "response", &response)?;
        Ok(response)
    })
}

fn error_details<J: Js>(js: J, error: &J::Value) -> JsResult<J> {
    for name in ["RangeError", "SyntaxError", "TypeError"] {
        // The error may be a proxy whose prototype lookup throws.
        match js.is_instance(error, &js.global_value(name)?) {
            Ok(true) => return js.record(&[("type", js.string(name))]),
            Ok(false) => {}
            Err(thrown) => {
                js.caught(thrown)?;
                return js.object();
            }
        }
    }
    js.object()
}

fn rehydrate<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    bind_callback(js, state, move |[state, fault, _]| {
        let image = js.truthy(&js.get(&state, "image")?);
        let expected = if image { "CodexImageError" } else { "CodexUsageError" };
        if js.text(&js.get(&fault, "type")?).as_deref() != Some(expected) {
            return Ok(js.undefined());
        }
        let mut status = js.get(&fault, "status")?;
        if js.nullish(&status) {
            status = js.undefined();
        }
        let cause = js.get(&fault, "cause")?;
        let options = if js.is_undefined(&cause) {
            js.undefined()
        } else {
            js.record(&[("cause", cause)])?
        };
        let args = [js.get(&fault, "message")?, js.get(&fault, "code")?, status, options];
        js.construct(&js.get(&state, "ErrorClass")?, &args)
    })
}
