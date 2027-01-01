use super::{Js, JsResult, open, promise, values::freeze};
use crate::js_glue::{Type, callback::callback_with};

pub(super) use raw::raw;
mod raw;

pub(super) fn json<J: Js>(js: J, [input, decode, runtime]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let callbacks = js.new_instance("Map", &[])?;
        let pipeline = js.record(&[("json", js.boolean(true))])?;
        let bridge = open::open(js, [input.clone(), pipeline, callbacks.clone()], hooks.clone())?;
        let decoded = js.object()?;
        let state = js.record(&[
            ("bridge", bridge.clone()),
            ("input", input.clone()),
            ("decode", decode),
            ("decoded", decoded.clone()),
        ])?;
        let decode = callback_with(js, &state, |js, state, args| {
            let value = args.first().cloned().unwrap_or_else(|| js.undefined());
            promise(js, move |scope| async move {
                let bridge = js.get(&state, "bridge")?;
                let usage = js.object()?;
                let signal = js.get(&bridge, "signal")?;
                let session = session(
                    js,
                    (&bridge, &js.get(&state, "input")?),
                    &value,
                    (&usage, signal, false),
                )?;
                let body = response_body(js, &value)?;
                let value = scope
                    .wait_result(Ok(js.invoke(
                        &js.get(&state, "decode")?,
                        &js.undefined(),
                        &[session, body],
                    )?))
                    .await?;
                js.set(&js.get(&state, "decoded")?, "value", &value)?;
                js.get(&usage, "reported")
            })
        })?;
        js.call(&callbacks, "set", &[js.string("decodeJson"), decode])?;
        let result = run(js, &runtime, &bridge);
        let result = match result {
            Ok(value) => scope.wait_result(Ok(value)).await,
            Err(error) => Err(error),
        };
        js.call(&callbacks, "delete", &[js.string("decodeJson")])?;
        scope.wait_result(Ok(js.call(&bridge, "close", &[])?)).await?;
        result?;
        if !js.has(&decoded, "value")? {
            let message = js.call(
                &js.string(""),
                "concat",
                &[js.get(&input, "displayName")?, js.string(" produced no JSON response")],
            )?;
            let error = js.construct(
                &js.get(&hooks, "ModelError")?,
                &[message, js.string("MALFORMED_RESPONSE")],
            )?;
            return Err(js.throw(error));
        }
        js.get(&decoded, "value")
    })
}

fn response_body<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if js.has(value, "bodyText")? {
        return js.call(&js.global_value("JSON")?, "parse", &[js.get(value, "bodyText")?]);
    }
    js.get(value, "body")
}

fn run<J: Js>(js: J, runtime: &J::Value, bridge: &J::Value) -> JsResult<J> {
    execute(js, runtime, bridge, "json")
}

fn execute<J: Js>(js: J, runtime: &J::Value, bridge: &J::Value, kind: &str) -> JsResult<J> {
    js.call(
        runtime,
        kind,
        &[
            js.get(bridge, "plan")?,
            js.get(bridge, "host")?,
            js.get(bridge, "taskOptions")?,
        ],
    )
}

fn session<J: Js>(
    js: J,
    (bridge, input): (&J::Value, &J::Value),
    payload: &J::Value,
    (usage, signal, raw): (&J::Value, J::Value, bool),
) -> JsResult<J> {
    let response = js.get(bridge, "response")?;
    if js.is_undefined(&response) {
        return Err(js.error("Error", "The provider HTTP response is unavailable"));
    }
    let record = js.record(&[
        ("response", response),
        ("url", js.get(payload, "url")?),
        ("origin", js.get(payload, "origin")?),
        ("requestLogId", js.get(payload, "requestLogId")?),
        ("signal", signal),
        ("accept", js.get(input, "accept")?),
        ("limits", js.get(bridge, "limits")?),
    ])?;
    for key in ["providerRequestId", "attemptId"] {
        let field = js.get(payload, key)?;
        if js.type_of(&field) != Type::Null {
            js.define(&record, key, &field)?;
        }
    }
    let update = callback_with(js, usage, |js, state, args| {
        let reported = args.first().cloned().unwrap_or_else(|| js.undefined());
        let usage_final = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let usage_final = if js.is_undefined(&usage_final) {
            js.boolean(true)
        } else {
            usage_final
        };
        let usage = js.record(&[("reported", reported), ("usageFinal", usage_final)])?;
        js.set(&state, "reported", &usage)?;
        Ok(js.undefined())
    })?;
    js.define(&record, "reportUsage", &update)?;
    let outcome = if raw {
        callback_with(js, usage, |js, state, args| {
            let status = args.first().cloned().unwrap_or_else(|| js.undefined());
            let failure = args.get(1).cloned().unwrap_or_else(|| js.undefined());
            let outcome = js.record(&[("status", status)])?;
            if !js.is_undefined(&failure) {
                js.define(&outcome, "failure", &failure)?;
            }
            js.set(&state, "outcome", &outcome)?;
            Ok(js.undefined())
        })?
    } else {
        js.function(move |_| Ok(js.undefined()))?
    };
    js.define(&record, "reportOutcome", &outcome)?;
    freeze(js, record)
}
