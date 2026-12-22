use super::optional;
use crate::js_glue::{Js, JsResult, callback::callback_with, promise::Scope, provider::values::freeze};

pub(super) fn headers<J: Js>(js: J, accept: J::Value) -> JsResult<J> {
    js.record(&[("content-type", accept.clone()), ("accept", accept)])
}

pub(super) fn body<J: Js>(js: J, value: Option<J::Value>, encoded: J::Value) -> JsResult<J> {
    let body = js.object()?;
    if let Some(value) = value {
        js.set(&body, "value", &value)?;
    } else {
        let getter = callback_with(js, &encoded, |js, encoded, _| js.parse(encoded))?;
        let descriptor = js.record(&[
            ("get", getter),
            ("enumerable", js.boolean(true)),
            ("configurable", js.boolean(true)),
        ])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[body.clone(), js.string("value"), descriptor],
        )?;
    }
    let bytes = js.call(
        &js.new_instance("TextEncoder", &[])?,
        "encode",
        std::slice::from_ref(&encoded),
    )?;
    js.set(&body, "encoded", &encoded)?;
    js.set(&body, "bytes", &js.get(&bytes, "length")?)?;
    Ok(body)
}

pub(super) struct Input<'a, J: Js> {
    pub batch: &'a J::Value,
    pub context: J::Value,
    pub connection: J::Value,
    pub path: J::Value,
    pub accept: J::Value,
    pub body: J::Value,
}

pub(super) async fn send<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    Input {
        batch,
        context,
        connection,
        path,
        accept,
        body,
    }: Input<'_, J>,
) -> JsResult<J> {
    let input = js.record(&[
        ("connection", connection),
        ("displayName", js.get(hooks, "displayName")?),
        ("provider", js.get(batch, "provider")?),
        ("model", js.get(batch, "model")?),
        ("path", path),
        ("accept", accept),
        ("body", body),
    ])?;
    if !js.is_undefined(&js.get(batch, "signal")?) {
        js.define(&input, "signal", &js.get(batch, "signal")?)?;
    }
    optional(js, &input, "context", context)?;
    let decode = js.function(move |[session, payload, _]| {
        let output = js.record(&[("payload", payload)])?;
        if !js.is_undefined(&js.get(&session, "providerRequestId")?) {
            js.define(&output, "providerRequestId", &js.get(&session, "providerRequestId")?)?;
        }
        freeze(js, output)
    })?;
    scope
        .wait_result(Ok(js.call(hooks, "transportJson", &[input, decode])?))
        .await
}
