mod body;
mod client;
mod fetch;

use super::{Js, JsResult, arg, freeze, invoke, policy};
use crate::js_glue::{Type, callback::callback_with};

pub(super) fn dispatch<J: Js>(js: J, name: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let first = js.get(args, "0")?;
    match name {
        "snapshotHttpSecurity" => snapshot(js, &first, &hooks),
        "createHttpClient" => client::create(js, &first, hooks),
        "connectHttpClient" => client::connect(js, first, hooks),
        "validateHttpEndpoint" => {
            let url = js.new_instance("URL", &[first])?;
            let options = endpoint_policy(js, &js.get(args, "1")?)?;
            policy(
                js,
                "endpoint",
                js.record(&[("endpoint", facts(js, &url)?), ("options", options)])?,
            )?;
            Ok(url)
        }
        "guardedHttpFetch" => {
            if js.type_of(&first) != Type::Function {
                return Err(js.error("TypeError", "MCP HTTP transport requires fetch"));
            }
            let state = js.record(&[("fetch", first), ("options", js.get(args, "1")?), ("hooks", hooks)])?;
            callback_with(js, &state, |js, state, args| {
                fetch::start(js, state, [arg(js, args, 0), arg(js, args, 1)])
            })
        }
        _ => merge_headers(js, first, js.get(args, "1")?),
    }
}

fn snapshot<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let allowed = js.get(options, "allowedOrigins")?;
    let result = js.object()?;
    if !js.nullish(&allowed) {
        let (map, _owner) = js.scoped_function(move |[origin, index, _]| canonical_origin(js, origin, index))?;
        let origins = js.call(&allowed, "map", &[map])?;
        if !js.is_undefined(&origins) {
            let unique = js.new_instance("Set", &[origins])?;
            let origins = js.call(&js.global_value("Array")?, "from", &[unique])?;
            js.set(&result, "allowedOrigins", &freeze(js, origins)?)?;
        }
    }
    for key in ["requireHttps", "allowPrivateNetwork", "allowRedirects"] {
        let require = key == "requireHttps";
        let opted_in = js.equal(&js.get(options, key)?, &js.boolean(!require));
        js.set(&result, key, &js.boolean(require != opted_in))?;
    }
    if !js.is_undefined(&js.get(options, "validateEndpoint")?) {
        js.set(&result, "validateEndpoint", &js.get(options, "validateEndpoint")?)?;
    }
    let defaults = js.get(hooks, "defaults")?;
    for (output, field, validate) in [
        ("maxTransportBytes", "maxTransportBytes", "positiveSafeInteger"),
        ("timeoutMs", "operationTimeoutMs", "timeoutMilliseconds"),
        ("teardownTimeoutMs", "closeTimeoutMs", "timeoutMilliseconds"),
    ] {
        let value = js.get(options, field)?;
        let value = if js.nullish(&value) {
            js.get(&defaults, field)?
        } else {
            value
        };
        js.set(
            &result,
            output,
            &invoke(js, hooks, validate, &[value, js.string(field)])?,
        )?;
    }
    freeze(js, result)
}

fn canonical_origin<J: Js>(js: J, origin: J::Value, index: J::Value) -> JsResult<J> {
    let fail = |suffix: &str| -> JsResult<J> {
        let message = js.call(
            &js.string("allowedOrigins["),
            "concat",
            &[index.clone(), js.string(suffix)],
        )?;
        Err(js.throw(js.new_instance("TypeError", &[message])?))
    };
    let url = match js.new_instance("URL", &[origin]) {
        Ok(url) => url,
        Err(error) => {
            js.caught(error)?;
            return fail("] must be an absolute URL");
        }
    };
    if credentials(js, &url)? {
        return fail("] must not contain credentials");
    }
    let protocol = js.get(&url, "protocol")?;
    if !js.equal(&protocol, &js.string("http:")) && !js.equal(&protocol, &js.string("https:")) {
        return fail("] must use http or https");
    }
    js.get(&url, "origin")
}

fn merge_headers<J: Js>(js: J, base: J::Value, extra: J::Value) -> JsResult<J> {
    let headers = js.new_instance("Headers", &[base])?;
    let overlay = js.new_instance("Headers", &[extra])?;
    let target = headers.clone();
    let (insert, _owner) = js.scoped_function(move |[value, key, _]| js.call(&target, "set", &[key, value]))?;
    js.call(&overlay, "forEach", &[insert])?;
    Ok(headers)
}

fn endpoint_policy<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    js.record(&[
        ("requireHttps", js.get(options, "requireHttps")?),
        ("allowPrivateNetwork", js.get(options, "allowPrivateNetwork")?),
        ("allowedOrigins", js.get(options, "allowedOrigins")?),
    ])
}

fn facts<J: Js>(js: J, url: &J::Value) -> JsResult<J> {
    js.record(&[
        ("protocol", js.get(url, "protocol")?),
        ("hostname", js.get(url, "hostname")?),
        ("origin", js.get(url, "origin")?),
        ("hasCredentials", js.boolean(credentials(js, url)?)),
    ])
}

fn credentials<J: Js>(js: J, url: &J::Value) -> JsResult<J, bool> {
    Ok(nonempty(js, &js.get(url, "username")?)? || nonempty(js, &js.get(url, "password")?)?)
}

fn nonempty<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(js.numeric(&js.get(value, "length")?).is_some_and(|length| length > 0.0))
}

fn cancel_response<J: Js>(js: J, response: &J::Value, hooks: &J::Value, timeout: J::Value) -> JsResult<J> {
    if js.equal(&js.get(response, "body")?, &js.null()) {
        return Ok(js.undefined());
    }
    let body = js.get(response, "body")?;
    let pending = js.call(&body, "cancel", &[])?;
    let settled = suppress(js, &pending)?;
    invoke(js, hooks, "waitForSettlement", &[settled, timeout])
}

fn suppress<J: Js>(js: J, pending: &J::Value) -> JsResult<J> {
    js.call(pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])
}
