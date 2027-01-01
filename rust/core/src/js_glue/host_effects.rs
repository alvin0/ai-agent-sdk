pub(super) mod body;
pub(super) mod timers;

use super::{
    Js, JsResult,
    promise::{Scope, promise},
};

pub(super) fn factory<J: Js>(js: J) -> JsResult<J> {
    let redirects = js.new_instance("WeakMap", &[])?;
    let invoke = js.function5(move |[redirects, method, first, second, third]| {
        let name = js.text(&method).unwrap_or_default();
        match name.as_str() {
            "sync" => sync(js, &first, second, third),
            "sleep" => timers::sleep_with(js, second, first, third),
            "fetch" => fetch(js, first, second, third),
            "missingCallback" => {
                let message = js.call(&js.string("Unknown Rust callback: "), "concat", &[first])?;
                Err(js.throw(js.new_instance("Error", &[message])?))
            }
            "timer" => timers::cancel_callback(js, first, second, js.truthy(&third)),
            "recordRedirect" => js.call_static(&redirects, "set", &[first, second]),
            "isRedirect" => js.call_static(&redirects, "has", &[first]),
            "redirectStatus" => js.call_static(&redirects, "get", &[first]),
            _ => Err(js.error("TypeError", "Unknown Rust host operation")),
        }
    })?;
    js.bind_private(&invoke, &[js.undefined(), redirects])
}

fn sync<J: Js>(js: J, options: &J::Value, kind: J::Value, payload: J::Value) -> JsResult<J> {
    let name = js.text(&kind).unwrap_or_default();
    match name.as_str() {
        "now" | "monotonic" => {
            let clock = if name == "now" { "Date" } else { "performance" };
            js.global_call("String", &[js.call(&js.global_value(clock)?, "now", &[])?])
        }
        "random" => random(js, payload),
        "trace" | "debug" | "info" | "warn" | "error" => {
            js.opt_call(options, "log", &[kind, payload])?;
            Ok(js.string(""))
        }
        _ => Err(js.error("Error", &format!("Unknown synchronous Rust effect: {name}"))),
    }
}

pub(super) fn random<J: Js>(js: J, payload: J::Value) -> JsResult<J> {
    let bytes = js.new_instance("Uint8Array", &[js.global_call("Number", &[payload])?])?;
    let length = js.numeric(&js.get(&bytes, "length")?).unwrap_or_default();
    let mut offset = 0.0;
    while offset < length {
        let slice = js.call(&bytes, "subarray", &[js.number(offset), js.number(offset + 65_536.0)])?;
        js.call(&js.global_value("crypto")?, "getRandomValues", &[slice])?;
        offset += 65_536.0;
    }
    Ok(bytes)
}

fn fetch<J: Js>(js: J, data: J::Value, request: J::Value, signal: J::Value) -> JsResult<J> {
    promise(js, |job| async move {
        let options = js.get(&data, "options")?;
        let redirect = js.get_static(&data, "redirect")?;
        let (status, headers, body) = exchange(js, &job, (&options, &redirect), (request, &signal)).await?;
        let body = match body {
            Some(reader) => body::wrap(js, reader)?,
            None => js.null(),
        };
        js.record(&[("status", status), ("headers", headers), ("body", body)])
    })
}

pub(super) type ResponseParts<V> = (V, V, Option<body::Reader<V>>);

pub(super) async fn exchange<J: Js>(
    js: J,
    job: &Scope<J>,
    (options, redirect_error): (&J::Value, &J::Value),
    (request, signal): (J::Value, &J::Value),
) -> JsResult<J, ResponseParts<J::Value>> {
    let init = js.record(&[
        ("method", js.get(&request, "method")?),
        ("headers", js.get(&request, "headers")?),
        ("body", js.get(&request, "body")?),
        ("redirect", js.string("manual")),
        ("signal", signal.clone()),
    ])?;
    let url = js.get(&request, "url")?;
    let request = if js.truthy(&js.get(options, "fetch")?) {
        js.call(options, "fetch", &[url.clone(), init])
    } else {
        js.global_call("fetch", &[url.clone(), init])
    };
    let response = job.wait_result(request).await?;
    prepare_response(js, (options, redirect_error), &response, (&url, signal))
}

fn prepare_response<J: Js>(
    js: J,
    (options, redirect_error): (&J::Value, &J::Value),
    response: &J::Value,
    (url, signal): (&J::Value, &J::Value),
) -> JsResult<J, ResponseParts<J::Value>> {
    let aborted = || -> JsResult<J, bool> { Ok(js.truthy(&js.get(signal, "aborted")?)) };
    if aborted()? || (!js.truthy(&js.get(options, "preserveResponse")?) && redirect(js, response, url)?) {
        return rejected_response(js, response, redirect_error, signal);
    }
    let status = js.get(response, "status")?;
    let mut headers = js.opt_call(options, "responseHeaders", std::slice::from_ref(response))?;
    if js.nullish(&headers) {
        let entries = js.call(&js.get(response, "headers")?, "entries", &[])?;
        headers = js.call(&js.global_value("Array")?, "from", &[entries])?;
    }
    let stream = js.get(response, "body")?;
    let body = if js.equal(&stream, &js.null())
        || js.equal(
            &js.opt_call(options, "takeBody", std::slice::from_ref(response))?,
            &js.boolean(false),
        ) {
        None
    } else {
        Some(body::create(
            js,
            js.get(response, "body")?,
            js.get(options, "onCancelBody")?,
        )?)
    };
    Ok((status, headers, body))
}

pub(super) fn redirect<J: Js>(js: J, response: &J::Value, url: &J::Value) -> JsResult<J, bool> {
    crate::provider_http::failure::redirect(
        js.text(&js.get(response, "type")?).as_deref(),
        || Ok(js.truthy(&js.get(response, "redirected")?)),
        || Ok(js.numeric(&js.get(response, "status")?)),
        || changed_url(js, response, url),
    )
}

fn changed_url<J: Js>(js: J, response: &J::Value, url: &J::Value) -> JsResult<J, bool> {
    let has_url = js
        .numeric(&js.get(&js.get(response, "url")?, "length")?)
        .unwrap_or_default()
        > 0.0;
    Ok(has_url
        && !js.equal(
            &js.get(response, "url")?,
            &js.get(&js.new_instance("URL", std::slice::from_ref(url))?, "href")?,
        ))
}

pub(super) fn rejected_response<J: Js, T>(
    js: J,
    response: &J::Value,
    constructor: &J::Value,
    signal: &J::Value,
) -> JsResult<J, T> {
    // A caller's cancel callback can modify the response headers. Capture
    // evidence first, but still release the body if inspecting headers fails.
    let request_id = if js.truthy(&js.get_static(signal, "aborted")?) {
        Ok(None)
    } else {
        redirect_id(js, response)
    };
    let body = js.get(response, "body")?;
    if !js.nullish(&body) {
        let cancel = js.call(&body, "cancel", &[js.get(signal, "reason")?])?;
        suppress(js, &cancel)?;
    }
    if js.truthy(&js.get(signal, "aborted")?) {
        return Err(js.throw(js.get(signal, "reason")?));
    }
    let status = js.get(response, "status")?;
    let error = js.construct(constructor, &[if js.truthy(&status) { status } else { js.null() }])?;
    if let Some(id) = request_id? {
        js.define(&error, "requestId", &js.string(&id))?;
    }
    Err(js.throw(error))
}

fn redirect_id<J: Js>(js: J, response: &J::Value) -> JsResult<J, Option<String>> {
    let headers = js.get_static(response, "headers")?;
    crate::provider_http::failure::request_id_from(|name| {
        js.opt_call(&headers, "get", &[js.string(name)])
            .map(|value| js.text(&value))
    })
}

fn suppress<J: Js>(js: J, pending: &J::Value) -> JsResult<J> {
    js.call(pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])
}

async fn settle_wait<J: Js>(job: &Scope<J>, value: JsResult<J>) -> JsResult<J> {
    match value {
        Ok(value) => job.wait_result(Ok(value)).await,
        Err(error) => Err(error),
    }
}
