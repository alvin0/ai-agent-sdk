//! The small Copilot leaves: editor headers, catalog bounds, the token body and device-login failures.

use super::values::freeze;
use crate::js_glue::{Js, JsResult};
use crate::provider_copilot::device;

pub(super) fn dispatch<J: Js>(js: J, [action, inputs, _]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let action = js.text(&action).unwrap_or_default();
    let first = js.get_static(&inputs, "0")?;
    let second = js.get_static(&inputs, "1")?;
    match action.as_str() {
        "editorHeaders" => editor_headers(js, &first, hooks),
        "catalogLimits" => catalog_limits(js, &first, hooks, false),
        "catalogCacheOptions" => js.call_static(
            hooks,
            "projectCopilotOptions",
            &[js.string("catalogCacheOptions"), first],
        ),
        "apiToken" => api_token(js, first, hooks),
        "deviceAborted" => device_failure(
            js,
            hooks,
            [
                js.string("the device login was cancelled"),
                js.string("aborted"),
                js.undefined(),
            ],
        ),
        "deviceFailure" => device_failure(js, hooks, [first, second, js.get_static(&inputs, "2")?]),
        "verificationUrl" => verification_url(js, first, &second, hooks),
        _ => super::copilot_flow::dispatch(js, &action, &inputs, hooks),
    }
}

pub(super) fn editor_headers<J: Js>(js: J, headers: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = js.record_static(&[
        ("editorVersion", js.opt_get_static(headers, "editorVersion")?),
        (
            "editorPluginVersion",
            js.opt_get_static(headers, "editorPluginVersion")?,
        ),
    ])?;
    freeze(
        js,
        js.call_static(hooks, "copilotPolicy", &[js.string("editorHeaders"), input])?,
    )
}

pub(super) fn catalog_limits<J: Js>(js: J, options: &J::Value, hooks: &J::Value, cache_default: bool) -> JsResult<J> {
    let keys = [
        "maxCatalogBytes",
        "maxCatalogModels",
        "maxCatalogChunks",
        "catalogTimeoutMs",
    ];
    // A getter may return a different value on a second read. Use the captured
    // numbers to decide whether an adapter can reuse the frozen default.
    let mut values: [J::Value; 4] = std::array::from_fn(|_| js.undefined());
    for (slot, key) in values.iter_mut().zip(keys) {
        *slot = js.get(options, key)?;
    }
    let insecure = !js.is_undefined(&js.get_static(options, "allowInsecureHttp")?);
    let reuse = cache_default && !insecure && values.iter().all(|value| js.is_undefined(value));
    let resolve = || {
        let input = js.object()?;
        for (key, mut value) in keys.into_iter().zip(values) {
            if js.nullish(&value) {
                value = js.undefined();
            }
            js.set_static(&input, key, &super::copilot_runtime::number(js, value)?)?;
        }
        if insecure {
            js.set_static(
                &input,
                "allowInsecureHttp",
                &js.get_static(options, "allowInsecureHttp")?,
            )?;
        }
        freeze(
            js,
            js.call_static(hooks, "copilotPolicy", &[js.string("catalogLimits"), input])?,
        )
    };
    if reuse {
        super::cached_default(js, hooks, "defaultCatalogLimits", resolve)
    } else {
        resolve()
    }
}

fn api_token<J: Js>(js: J, raw: J::Value, hooks: &J::Value) -> JsResult<J> {
    let result = js.call_static(hooks, "copilotPolicy", &[js.string("parseToken"), raw])?;
    let error = js.get_static(&result, "error")?;
    if !js.is_undefined(&error) {
        return Err(js.throw(js.call_static(hooks, "rehydrate", &[error])?));
    }
    freeze(js, js.get_static(&result, "value")?)
}

fn device_failure<J: Js>(js: J, hooks: &J::Value, [message, reason, cause]: [J::Value; 3]) -> JsResult<J> {
    let failure = js.call_static(hooks, "credentialFailure", &[message, cause])?;
    js.construct(&js.get_static(hooks, "CopilotDeviceLoginError")?, &[failure, reason])
}

fn verification_url<J: Js>(js: J, raw: J::Value, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let fail = |message: &str, cause: J::Value| -> JsResult<J, J::Error> {
        let error = js.call_static(
            hooks,
            "deviceFailure",
            &[js.string(message), js.string("failed"), cause],
        )?;
        Ok(js.throw(error))
    };
    let url = match js.new_instance("URL", &[raw]) {
        Ok(url) => url,
        Err(error) => {
            let cause = js.caught(error)?;
            return Err(fail(device::VERIFY_INVALID, cause)?);
        }
    };
    let protocol = js.text(&js.get_static(&url, "protocol")?).unwrap_or_default();
    let insecure = js.get_static(options, "allowInsecureIssuer")?;
    let allowed = js.type_of(&insecure) == crate::js_glue::Type::Boolean && js.truthy(&insecure);
    if !device::verification_allowed(&protocol, allowed) {
        return Err(fail(device::VERIFY_SECURE, js.undefined())?);
    }
    js.get_static(&url, "href")
}
