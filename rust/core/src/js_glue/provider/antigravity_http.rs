use super::{codex_http::cancel, generation::default};
use crate::js_glue::{Js, JsResult, callback::callback_with, promise::promise};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let first = js.get(&args, "0")?;
    let second = js.get(&args, "1")?;
    match method {
        "antigravityRequestJson" => {
            let init = second;
            let headers = js.new_instance("Headers", &[js.get(&init, "headers")?])?;
            let head = crate::js_glue::iterable::collect(js, &headers)?;
            let input = js.record(&[
                ("url", first),
                ("method", js.get(&init, "method")?),
                ("headers", head),
                ("body", js.get(&init, "body")?),
            ])?;
            task(js, &hooks, ("http", input), [js.get(&args, "2")?, js.object()?, init])
        }
        "antigravityAbortable" => abortable(js, hooks, first, second),
        _ => {
            let operation = js.text(&first).unwrap_or_default();
            task(
                js,
                &hooks,
                (&operation, second),
                [js.get(&args, "2")?, js.get(&args, "3")?, js.get(&args, "4")?],
            )
        }
    }
}

pub(super) fn task<J: Js>(
    js: J,
    hooks: &J::Value,
    (operation, input): (&str, J::Value),
    [options, callbacks, extra]: [J::Value; 3],
) -> JsResult<J> {
    let fetch = js.get(&options, "fetch")?;
    let signal = js.get(&options, "signal")?;
    let configuration = configuration(js, &options)?;
    let runtime = js.call(hooks, "rust", &[])?;
    let qualified = js.string(&format!("antigravity.{operation}"));
    let plan = js.object()?;
    js.spread(&plan, input)?;
    js.set(&plan, "options", &configuration)?;
    let entries = js.call(&js.global_value("Object")?, "entries", &[callbacks])?;
    let callbacks = js.new_instance("Map", &[entries])?;
    let user_info = if operation == "login" {
        default(js, js.get(&configuration, "userInfoUrl")?, || {
            Ok(js.string(crate::provider_antigravity::USER_INFO_URL))
        })?
    } else {
        js.undefined()
    };
    let state = js.array(&[hooks.clone(), fetch, extra, user_info])?;
    let fetch = callback_with(js, &state, |js, data, args| {
        let input = args.first().cloned().unwrap_or_else(|| js.undefined());
        let init = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        fetch_effect(js, data, input, init)
    })?;
    let host = js.record(&[
        ("callbacks", callbacks),
        ("preserveResponse", js.boolean(true)),
        ("fetch", fetch),
    ])?;
    let rehydrate = callback_with(js, hooks, error)?;
    js.call(
        &runtime,
        "run",
        &[qualified, plan, host, signal, js.boolean(false), rehydrate],
    )
}

fn configuration<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let output = js.object()?;
    for field in [
        "clientId",
        "clientSecret",
        "authorizationUrl",
        "tokenUrl",
        "userInfoUrl",
        "baseUrl",
        "userAgent",
        "projectId",
        "maxResponseBytes",
        "requestTimeoutMs",
        "allowInsecureHttp",
        "redirectUri",
        "streamIdleTimeoutMs",
        "maxSseEventChars",
    ] {
        let mut value = js.get(options, field)?;
        if matches!(
            field,
            "maxResponseBytes" | "requestTimeoutMs" | "streamIdleTimeoutMs" | "maxSseEventChars"
        ) && !js.is_undefined(&value)
            && !js.numeric(&value).is_some_and(f64::is_finite)
        {
            value = js.object()?;
        }
        js.set(&output, field, &value)?;
    }
    Ok(output)
}

fn fetch_effect<J: Js>(js: J, state: J::Value, input: J::Value, original: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let body = js.opt_get(&original, "body")?;
        let headers = js.opt_get(&original, "headers")?;
        let rest = js.object()?;
        let method = js.opt_get(&original, "method")?;
        if js.equal(&method, &js.string("GET")) && js.equal(&input, &js.get(&state, "3")?) {
            js.copy_except(&rest, &original, &["body", "headers", "method"])?;
        } else {
            js.copy_except(&rest, &original, &["body", "headers"])?;
        }
        let url = js.new_instance("URL", &[input])?;
        let fetch = default(js, js.get(&state, "1")?, || js.global_value("fetch"))?;
        let init = js.object()?;
        js.spread(&init, js.get(&state, "2")?)?;
        js.spread(&init, rest)?;
        let headers = js.new_instance("Headers", &[headers])?;
        let headers = js.call(&js.global_value("Object")?, "fromEntries", &[headers])?;
        js.set(&init, "headers", &headers)?;
        if js.is_instance(&body, &js.global_value("Uint8Array")?)? {
            let options = js.record(&[("ignoreBOM", js.boolean(true))])?;
            let decoder = js.new_instance("TextDecoder", &[js.string("utf-8"), options])?;
            js.set(&init, "body", &js.call(&decoder, "decode", &[body])?)?;
        }
        let response = scope
            .wait_result(js.invoke(&fetch, &js.undefined(), &[url, init]))
            .await?;
        if js.truthy(&js.get(&response, "redirected")?)
            || js.equal(&js.get(&response, "type")?, &js.string("opaqueredirect"))
        {
            cancel(js, &response)?;
            let hooks = js.get(&state, "0")?;
            let error = js.construct(
                &js.get(&hooks, "AgentSdkError")?,
                &[
                    js.string("Antigravity refused a redirected response"),
                    js.string("ANTIGRAVITY_HTTP_ERROR"),
                ],
            )?;
            return Err(js.throw(error));
        }
        Ok(response)
    })
}

fn error<J: Js>(js: J, hooks: J::Value, args: &[J::Value]) -> JsResult<J> {
    let fault = args.first().cloned().unwrap_or_else(|| js.undefined());
    if !js.equal(&js.get(&fault, "type")?, &js.string("AntigravityHttpError")) {
        return Ok(js.undefined());
    }
    let status = js.get(&js.get(&fault, "details")?, "status")?;
    js.construct(
        &js.get(&hooks, "AntigravityHttpError")?,
        &[status, js.get(&fault, "code")?],
    )
}

fn abortable<J: Js>(js: J, hooks: J::Value, pending: J::Value, signal: J::Value) -> JsResult<J> {
    js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
    let frame = js.record(&[("pending", pending)])?;
    let wait = callback_with(js, &frame, |js, frame, _| {
        promise(js, |scope| async move {
            let value = scope.wait_result(js.get(&frame, "pending")).await?;
            js.set(&frame, "value", &value)?;
            Ok(js.undefined())
        })
    })?;
    let options = js.record(&[("signal", signal)])?;
    let callbacks = js.record(&[("wait", wait)])?;
    let result = task(
        js,
        &hooks,
        ("await", js.object()?),
        [options, callbacks, js.undefined()],
    )?;
    let finish = callback_with(js, &frame, |js, frame, _| js.get(&frame, "value"))?;
    js.call(&result, "then", from_ref(&finish))
}
