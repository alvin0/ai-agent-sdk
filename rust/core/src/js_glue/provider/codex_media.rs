//! Codex usage and image endpoints: the pinned URLs and the standalone request each one runs.

use crate::js_glue::{Js, JsResult, Type, promise::promise};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "usageUrl" => endpoint_url(js, input("0")?, "usagePath", hooks),
        "imageUrl" => endpoint_url(js, input("0")?, "imagePath", hooks),
        "usage" => usage(js, input("0")?, hooks.clone()),
        "image" => image(js, input("0")?, hooks.clone()),
        _ => super::codex_standalone::dispatch(js, action, inputs, hooks),
    }
}

fn endpoint_url<J: Js>(js: J, base: J::Value, operation: &str, hooks: &J::Value) -> JsResult<J> {
    let url = js.new_instance("URL", &[base])?;
    let length = |key: &str| -> JsResult<J, bool> {
        Ok(js.numeric(&js.get(&js.get(&url, key)?, "length")?).unwrap_or_default() != 0.0)
    };
    let credentials = js.boolean(length("username")? || length("password")?);
    let facts = js.array(&[
        js.get(&url, "pathname")?,
        js.get(&url, "hostname")?,
        credentials,
        js.get(&url, "protocol")?,
    ])?;
    let path = js.call(hooks, "policy", &[js.string(operation), facts])?;
    js.set(&url, "pathname", &path)?;
    js.set(&url, "search", &js.string(""))?;
    js.set(&url, "hash", &js.string(""))?;
    js.get(&url, "href")
}

fn fetch_of<J: Js>(js: J, options: &J::Value, message: &str) -> JsResult<J> {
    let mut fetch = js.get(options, "fetch")?;
    if js.nullish(&fetch) {
        fetch = js.global_value("fetch")?;
    }
    if js.type_of(&fetch) != Type::Function {
        return Err(js.error("TypeError", message));
    }
    Ok(fetch)
}

fn usage<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let url = js.call(&hooks, "codexUsageUrl", &[js.get(&options, "baseUrl")?])?;
        let limits = js.call(&hooks, "standaloneLimits", &[js.boolean(false), options.clone()])?;
        let fetch = fetch_of(js, &options, "Codex usage requires fetch")?;
        let request = js.object()?;
        js.spread(&request, limits)?;
        js.set(&request, "url", &url)?;
        js.set(&request, "fetch", &fetch)?;
        let auth = js.array(&[js.get(&options, "authStore")?, js.get(&options, "oauth")?])?;
        js.set(&request, "auth", &auth)?;
        js.set(&request, "headers", &options)?;
        signal_into(js, &request, js.get(&options, "signal")?)?;
        let args = [
            request,
            js.get(&hooks, "CodexUsageError")?,
            js.get(&hooks, "parseCodexUsageBody")?,
        ];
        scope.wait_result(js.call(&hooks, "runStandalone", &args)).await
    })
}

fn signal_into<J: Js>(js: J, request: &J::Value, signal: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&signal) {
        js.set(request, "signal", &signal)?;
    }
    Ok(())
}

fn image_body<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let optional = |key: &str| -> JsResult<J> {
        let value = js.get(options, key)?;
        if js.is_undefined(&value) {
            js.array(&[])
        } else {
            js.array(&[value])
        }
    };
    let facts = js.array(&[
        js.get(options, "prompt")?,
        js.get(options, "model")?,
        optional("quality")?,
        optional("size")?,
        optional("background")?,
    ])?;
    js.call(hooks, "policy", &[js.string("imageBody"), facts])
}

/// The OAuth signal and the call signal together, when both exist.
fn image_signal<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let oauth = js.opt_get(&js.get(options, "oauth")?, "signal")?;
    let signal = js.get(options, "signal")?;
    if js.truthy(&oauth) && js.truthy(&signal) {
        let both = js.array(&[oauth, signal])?;
        return js.call(&js.global_value("AbortSignal")?, "any", &[both]);
    }
    Ok(if js.nullish(&oauth) { signal } else { oauth })
}

fn image<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let url = js.call(&hooks, "codexImageUrl", &[js.get(&options, "baseUrl")?])?;
        let body = image_body(js, &options, &hooks)?;
        let limits = js.call(&hooks, "standaloneLimits", &[js.boolean(true), options.clone()])?;
        let fetch = fetch_of(js, &options, "Codex Images requires fetch")?;
        let signal = image_signal(js, &options)?;
        let request = js.object()?;
        js.spread(&request, limits)?;
        for (key, value) in [
            ("url", url),
            ("body", body),
            ("fetch", fetch),
            ("headers", options.clone()),
        ] {
            js.set(&request, key, &value)?;
        }
        let oauth = js.object()?;
        js.spread(&oauth, js.get(&options, "oauth")?)?;
        js.set(&oauth, "refreshIfNeeded", &js.boolean(true))?;
        js.set(&oauth, "requireVersionedRefresh", &js.boolean(true))?;
        js.set(&request, "auth", &js.array(&[js.get(&options, "authStore")?, oauth])?)?;
        signal_into(js, &request, signal)?;
        let args = [request, js.get(&hooks, "CodexImageError")?];
        scope.wait_result(js.call(&hooks, "runStandalone", &args)).await
    })
}
