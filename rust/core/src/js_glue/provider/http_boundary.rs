mod guard;
pub(super) use guard::{race, reason};

use super::values::{freeze, js_value, json_value, policy};
use crate::js_glue::{
    Js, JsResult, Type,
    promise::{Deferred, Scope, promise},
};
use serde_json::{Value, json};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let [first, second, third] = args;
    match action {
        "httpEndpoint" => endpoint(js, [first, second, third], &hooks),
        "httpRedactQuery" => redact_query(js, [first, second], &hooks),
        "httpRedactHeaders" => {
            let keys = js.call(&js.global_value("Object")?, "keys", std::slice::from_ref(&first))?;
            let mut names = serde_json::Map::new();
            for key in js.elements(&keys)? {
                names.insert(js.text(&key).unwrap_or_default(), Value::Null);
            }
            let input = json!([names, json_value(js, second)?]);
            let mask = policy((js, &hooks), "redactHeaders", &input, |_, _| Ok(Value::Null))?;
            let output = js.object()?;
            for (name, redacted) in mask.as_object().into_iter().flatten() {
                let value = js.get(&first, name)?;
                let value = if redacted.is_null() {
                    value
                } else {
                    js_value(js, redacted)?
                };
                js.define(&output, name, &value)?;
            }
            Ok(output)
        }
        "httpSafeFailure" => {
            let facts = js.record(&[("code", js.get(&first, "code")?), ("status", js.get(&first, "status")?)])?;
            let result = policy((js, &hooks), "safeFailure", &json!([json_value(js, facts)?]), |_, _| {
                Ok(Value::Null)
            })?;
            freeze(js, js_value(js, &result)?)
        }
        "httpAbortError" => {
            let message = js.call(
                &js.string(""),
                "concat",
                &[first, js.string(" request aborted by caller")],
            )?;
            model_error(js, &hooks, (message, "ABORTED"), second)
        }
        "httpCancelBody" => promise(js, move |scope| async move {
            let _ = cancel_body(js, &scope, &first).await;
            Ok(js.undefined())
        }),
        "httpRace" => promise(js, move |scope| async move {
            let pending = guard::race(js, first, second)?;
            scope.wait_result(Ok(pending)).await
        }),
        "httpWithAbortSignal" => guard::stream(js, first, second, hooks),
        _ => Err(js.error("TypeError", "Unknown provider HTTP boundary operation")),
    }
}

pub(super) fn endpoint<J: Js>(js: J, args: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let input = json_value(js, js.array(&args)?)?;
    let mut endpoint = js.undefined();
    policy((js, hooks), "endpoint", &input, |effect, value| {
        let value = js_value(js, &value)?;
        if effect == "baseUrl" {
            let base = parse_url(js, hooks, value, "provider baseUrl is not a valid absolute URL")?;
            let credentials = nonempty(js, &base, &["username", "password"])?;
            let query_or_fragment = nonempty(js, &base, &["search", "hash"])?;
            return Ok(json!({
                "href": json_value(js, js.get(&base, "href")?)?,
                "origin": json_value(js, js.get(&base, "origin")?)?,
                "protocol": json_value(js, js.get(&base, "protocol")?)?,
                "credentials": credentials, "queryOrFragment": query_or_fragment,
            }));
        }
        endpoint = parse_url(js, hooks, value, "provider endpoint path produced an invalid URL")?;
        Ok(json!({"origin": json_value(js, js.get(&endpoint, "origin")?)?}))
    })?;
    Ok(endpoint)
}

fn model_error<J: Js>(js: J, hooks: &J::Value, (message, code): (J::Value, &str), cause: J::Value) -> JsResult<J> {
    let details = js.record(&[("cause", cause)])?;
    js.construct(&js.get(hooks, "ModelError")?, &[message, js.string(code), details])
}

fn parse_url<J: Js>(js: J, hooks: &J::Value, value: J::Value, message: &str) -> JsResult<J> {
    match js.new_instance("URL", &[value]) {
        Ok(url) => Ok(url),
        Err(error) => Err(js.throw(model_error(
            js,
            hooks,
            (js.string(message), "INVALID_REQUEST"),
            js.caught(error)?,
        )?)),
    }
}

fn nonempty<J: Js>(js: J, url: &J::Value, keys: &[&str]) -> JsResult<J, bool> {
    for key in keys {
        if !js.equal(&js.get(url, key)?, &js.string("")) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn redact_query<J: Js>(js: J, [original, names]: [J::Value; 2], hooks: &J::Value) -> JsResult<J> {
    let input = json_value(js, js.array(&[original, names, js.boolean(true)])?)?;
    let mut parsed = js.undefined();
    let result = policy((js, hooks), "redactQuery", &input, |effect, value| {
        if effect == "queryKeys" {
            parsed = match js.new_instance("URL", &[js_value(js, &value)?]) {
                Ok(url) => url,
                Err(error) => {
                    js.caught(error)?;
                    return Ok(Value::Null);
                }
            };
            let keys = js.call(&js.get(&parsed, "searchParams")?, "keys", &[])?;
            return json_value(js, js.call(&js.global_value("Array")?, "from", &[keys])?);
        }
        let keys = js_value(js, &value)?;
        for name in js.elements(&keys)? {
            js.call(
                &js.get(&parsed, "searchParams")?,
                "set",
                &[name, js.string("[REDACTED]")],
            )?;
        }
        json_value(js, js.get(&parsed, "href")?)
    })?;
    js_value(js, &result)
}

async fn cancel_body<J: Js>(js: J, scope: &Scope<J>, response: &J::Value) -> JsResult<J> {
    if js.type_of(&js.get(response, "body")?) == Type::Null || js.truthy(&js.get(&js.get(response, "body")?, "locked")?)
    {
        return Ok(js.undefined());
    }
    let response = response.clone();
    let callback = js.function(move |_| js.call(&js.get(&response, "body")?, "cancel", &[]))?;
    let pending = js.call(
        &js.call(&js.global_value("Promise")?, "resolve", &[])?,
        "then",
        from_ref(&callback),
    )?;
    settle_bounded(js, scope, pending).await
}

async fn settle_bounded<J: Js>(js: J, scope: &Scope<J>, pending: J::Value) -> JsResult<J> {
    let deferred = Deferred::new(js)?;
    let resolve = deferred.resolve;
    let done = js.function(move |_| js.invoke(&resolve, &js.undefined(), &[]))?;
    js.call(&pending, "then", &[done.clone(), done.clone()])?;
    let timer = js.timer(30_000.0, &done)?;
    let result = scope.wait_result(Ok(deferred.promise)).await;
    js.clear_timer(timer)?;
    result
}
