use super::{codex_refresh::policy, generation::default};
use crate::js_glue::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::{Scope, promise},
};
use crate::provider_codex::login::{MAX_BYTES, MAX_CHUNKS, TIMEOUT_MS};

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let [first, second, third] = args;
    match action {
        "codexIssuer" => issuer(js, &hooks, &first),
        "codexClientId" => client(js, &hooks, &first),
        "codexFetch" => promise(js, |scope| async move {
            fetch(js, &scope, &hooks, [first, second, third]).await
        }),
        "codexReadText" => promise(
            js,
            |scope| async move { read(js, &scope, &hooks, [first, second]).await },
        ),
        "codexReadJson" => promise(js, |scope| async move {
            let body = read(js, &scope, &hooks, [first.clone(), third]).await?;
            policy(
                (js, &hooks),
                "oauthJson",
                js.array(&[body, second, js.get(&first, "status")?])?,
                None,
            )
        }),
        "codexRequired" => {
            let fields = js.array(&[
                js.call(&js.global_value("Reflect")?, "get", &[first, second.clone()])?,
                second,
                third,
            ])?;
            policy((js, &hooks), "oauthString", fields, None)
        }
        _ => positive(js, &hooks, first, second),
    }
}

pub(super) fn issuer<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let configured = default(js, js.get(options, "issuer")?, || js.get(hooks, "issuer"))?;
    let url = js.new_instance("URL", &[configured])?;
    let credentials = js.truthy(&js.get(&url, "username")?) || js.truthy(&js.get(&url, "password")?);
    let protocol = js.get(&url, "protocol")?;
    let allow_http = js.equal(&js.get(options, "allowInsecureIssuer")?, &js.boolean(true));
    let facts = js.array(&[
        js.boolean(credentials),
        protocol,
        js.boolean(allow_http),
        js.get(&url, "href")?,
    ])?;
    policy((js, hooks), "oauthIssuer", facts, None)
}

pub(super) fn client<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    default(js, js.get(options, "clientId")?, || js.get(hooks, "clientId"))
}

async fn fetch<J: Js>(js: J, scope: &Scope<J>, hooks: &J::Value, [options, input, init]: [J::Value; 3]) -> JsResult<J> {
    let issuer = js.new_instance("URL", &[issuer(js, hooks, &options)?])?;
    let url = js.new_instance("URL", &[input])?;
    let origin = js.array(&[js.get(&url, "origin")?, js.get(&issuer, "origin")?])?;
    policy((js, hooks), "oauthOrigin", origin, None)?;
    let timeout = limit((js, hooks), &options, "requestTimeoutMs", f64::from(TIMEOUT_MS))?;
    let fetch = default(js, js.get(&options, "fetch")?, || js.global_value("fetch"))?;
    if js.type_of(&fetch) != Type::Function {
        return Err(js.error("TypeError", "Codex OAuth requires fetch"));
    }
    let method = js.get(&init, "method")?;
    let headers = default(js, js.get(&init, "headers")?, || js.object())?;
    let headers = js.call(&js.global_value("Object")?, "entries", &[headers])?;
    let request = js.record(&[
        ("url", js.get(&url, "href")?),
        ("method", method),
        ("headers", headers),
        ("body", js.get(&init, "body")?),
        ("what", js.string("OAuth")),
        ("mode", js.string("open")),
        ("timeoutMs", timeout),
    ])?;
    let data = js.record(&[
        ("hooks", hooks.clone()),
        ("fetch", fetch),
        ("options", options.clone()),
        ("url", url),
        ("init", init),
    ])?;
    let fetch = callback_with(js, &data, |js, data, args| {
        let effect = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        fetch_effect(js, data, effect)
    })?;
    let host = js.record(&[
        ("preserveResponse", js.boolean(true)),
        ("takeBody", js.function(move |_| Ok(js.boolean(false)))?),
        ("fetch", fetch),
    ])?;
    scope
        .wait_result(js.call(
            hooks,
            "task",
            &[js.string("codexExchange"), request, host, js.get(&options, "signal")?],
        ))
        .await?;
    js.get(&data, "response")
}

fn fetch_effect<J: Js>(js: J, data: J::Value, effect: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let options = js.get(&data, "options")?;
        let signal = js.get(&options, "signal")?;
        let effect_signal = js.opt_get(&effect, "signal")?;
        let active = if js.truthy(&signal) && js.truthy(&effect_signal) {
            js.call(
                &js.global_value("AbortSignal")?,
                "any",
                &[js.array(&[signal, effect_signal.clone()])?],
            )?
        } else {
            default(js, signal, || default(js, effect_signal.clone(), || Ok(js.null())))?
        };
        let init = js.object()?;
        js.spread(&init, js.get(&data, "init")?)?;
        js.set(&init, "signal", &active)?;
        js.set(&init, "redirect", &js.string("manual"))?;
        let body = js.opt_get(&effect, "body")?;
        if js.is_instance(&body, &js.global_value("Uint8Array")?)? {
            let text = js.call(&js.new_instance("TextDecoder", &[])?, "decode", &[body])?;
            js.set(&init, "body", &text)?;
        }
        let url = js.get(&data, "url")?;
        let response = scope
            .wait_result(js.invoke(&js.get(&data, "fetch")?, &js.undefined(), &[url.clone(), init]))
            .await?;
        js.set(&data, "response", &response)?;
        if js.truthy(&js.opt_get(&effect_signal, "aborted")?) {
            cancel(js, &response)?;
            js.call(&effect_signal, "throwIfAborted", &[])?;
        }
        scope
            .wait_result(js.call(
                &js.get(&data, "hooks")?,
                "rejectCodexRedirect",
                &[
                    response.clone(),
                    js.get(&url, "href")?,
                    js.string("OAuth"),
                    js.number(f64::from(TIMEOUT_MS)),
                ],
            ))
            .await?;
        Ok(response)
    })
}

pub(super) fn cancel<J: Js>(js: J, response: &J::Value) -> JsResult<J, ()> {
    let body = js.get(response, "body")?;
    if !js.nullish(&body) {
        let cancel = js.call(&body, "cancel", &[])?;
        js.call(&cancel, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
    }
    Ok(())
}

async fn read<J: Js>(js: J, scope: &Scope<J>, hooks: &J::Value, [response, options]: [J::Value; 2]) -> JsResult<J> {
    let settings = js.record(&[
        (
            "maxBytes",
            limit((js, hooks), &options, "maxResponseBytes", f64::from(MAX_BYTES))?,
        ),
        (
            "maxChunks",
            limit((js, hooks), &options, "maxResponseChunks", f64::from(MAX_CHUNKS))?,
        ),
        (
            "timeoutMs",
            limit((js, hooks), &options, "requestTimeoutMs", f64::from(TIMEOUT_MS))?,
        ),
        ("what", js.string("OAuth response")),
        ("mode", js.string("text")),
    ])?;
    scope
        .wait_result(js.call(
            hooks,
            "readResponse",
            &[response, settings, js.get(&options, "signal")?],
        ))
        .await
}

fn limit<J: Js>((js, hooks): (J, &J::Value), options: &J::Value, field: &str, fallback: f64) -> JsResult<J> {
    let value = default(js, js.get(options, field)?, || Ok(js.number(fallback)))?;
    positive(js, hooks, value, js.string(field))
}

fn positive<J: Js>(js: J, hooks: &J::Value, value: J::Value, field: J::Value) -> JsResult<J> {
    policy(
        (js, hooks),
        "positiveInteger",
        js.array(&[value, field, js.string("Codex OAuth")])?,
        None,
    )
}

pub(super) fn required<J: Js>(
    (js, hooks): (J, &J::Value),
    source: &J::Value,
    key: &str,
    name: &J::Value,
) -> JsResult<J> {
    let fields = js.array(&[js.get(source, key)?, js.string(key), name.clone()])?;
    policy((js, hooks), "oauthString", fields, None)
}
