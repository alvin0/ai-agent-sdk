//! `glue('fetchObservation', [action, inputs], hooks)`: the Fetch observation exporter — option
//! capture, the retried send loop and its single attempts, both exporter shapes and `waitUntil`.
//! Timers, signal races and bounded body reads live in `observation_fetch_transport`.

use super::node_observation::runtime_policy;
use super::{
    Js, JsResult, Type,
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let action = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let inputs = js.get(&args, "1")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "resolveOptions" => resolve_options(js, &hooks, &at("0")?),
        "sendBatch" => send_batch(js, hooks, [at("0")?, at("1")?, at("2")?]),
        "exporterId" => exporter_id(js, &hooks, &at("0")?),
        "exportBatch" => {
            let (options, batch, signal) = (at("0")?, at("1")?, at("2")?);
            promise(js, move |scope| async move {
                let id = js.get(&batch, "batchId")?;
                let count = js.get(&js.get(&batch, "events")?, "length")?;
                let shape = js.record(&[("id", id.clone()), ("count", count), ("value", batch)])?;
                let result = scope
                    .wait_result(start_send(js, hooks, [options, shape, signal]))
                    .await?;
                let output = js.record(&[("batchId", id)])?;
                js.spread(&output, result)?;
                freeze(js, output)
            })
        }
        "plugin" => plugin(js, hooks, &at("0")?),
        "waitUntil" => wait_until(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        _ => super::observation_fetch_transport::dispatch(js, &action, &inputs, hooks),
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

fn is_function<J: Js>(js: J, value: &J::Value) -> bool {
    js.type_of(value) == Type::Function
}

fn validate<J: Js>(js: J, options: &J::Value) -> JsResult<J, ()> {
    if !is_function(js, &js.opt_get(options, "fetch")?) && !is_function(js, &js.global_value("fetch")?) {
        return Err(js.error("TypeError", "Fetch observation exporter requires fetch"));
    }
    for name in ["random", "delay", "now"] {
        let value = js.get(options, name)?;
        if !js.is_undefined(&value) && !is_function(js, &value) {
            return Err(js.error("TypeError", &format!("{name} must be a function")));
        }
    }
    Ok(())
}

/// The captured exporter options: policy limits, the parsed endpoint, headers and injected effects.
fn resolve_options<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    validate(js, options)?;
    let state = js.record(&[("options", options.clone())])?;
    let effects = bind_callback(js, &state, move |[state, kind, value]| {
        option_effect(js, &state, &kind, &value)
    })?;
    let limits = runtime_policy(js, hooks, ("fetch.options", js.null()), &[effects])?;
    let result = js.object()?;
    js.spread(&result, limits.clone())?;
    js.set(&result, "endpoint", &js.get(&state, "endpoint")?)?;
    js.set(&result, "headers", &freeze(js, js.get(&limits, "headers")?)?)?;
    let defaults = [
        ("fetch", js.global_value("fetch")?),
        ("random", js.get(&js.global_value("Math")?, "random")?),
        ("delay", js.get(hooks, "abortableDelay")?),
        ("now", js.get(&js.global_value("Date")?, "now")?),
    ];
    for (name, fallback) in defaults {
        let value = js.get(options, name)?;
        js.set(&result, name, &if js.nullish(&value) { fallback } else { value })?;
    }
    freeze(js, result)
}

fn option_effect<J: Js>(js: J, state: &J::Value, kind: &J::Value, value: &J::Value) -> JsResult<J> {
    let options = js.get(state, "options")?;
    match js.text(kind).as_deref() {
        Some("endpoint") => {
            let endpoint = js.new_instance("URL", &[js.get(&options, "endpoint")?])?;
            js.set(state, "endpoint", &endpoint)?;
            let filled = |key: &str| -> JsResult<J, bool> {
                Ok(js.text(&js.get(&endpoint, key)?).is_some_and(|text| !text.is_empty()))
            };
            let credentials = filled("username")? || filled("password")?;
            js.record(&[
                ("hasCredentials", js.boolean(credentials)),
                ("hostname", js.get(&endpoint, "hostname")?),
                ("protocol", js.get(&endpoint, "protocol")?),
                (
                    "allowInsecureHttp",
                    js.boolean(js.truthy(&js.get(&options, "allowInsecureHttp")?)),
                ),
            ])
        }
        Some("headers") => sanitized_headers(js, &js.get(&options, "headers")?),
        _ => {
            let key = js.text(&js.get(value, "key")?).unwrap_or_default();
            let option = js.get(&options, &key)?;
            let option = if js.nullish(&option) {
                js.get(value, "default")?
            } else {
                option
            };
            Ok(if js.type_of(&option) == Type::Number {
                option
            } else {
                js.null()
            })
        }
    }
}

/// Header values that are not strings become `null` for the policy to reject.
fn sanitized_headers<J: Js>(js: J, headers: &J::Value) -> JsResult<J> {
    let result = js.object()?;
    if js.nullish(headers) {
        return Ok(result);
    }
    for entry in js.elements(&js.call(&js.global_value("Object")?, "entries", std::slice::from_ref(headers))?)? {
        let (name, header) = (js.get(&entry, "0")?, js.get(&entry, "1")?);
        let header = if js.type_of(&header) == Type::String {
            header
        } else {
            js.null()
        };
        js.set(&result, &js.text(&name).unwrap_or_default(), &header)?;
    }
    Ok(result)
}

fn exporter_id<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    if js.type_of(options) != Type::Object {
        return Err(js.error("TypeError", "Fetch observation exporter options are required"));
    }
    let id = js.get(options, "id")?;
    let id = if js.nullish(&id) { js.string("fetch") } else { id };
    runtime_policy(js, hooks, ("fetch.id", id.clone()), &[])?;
    Ok(id)
}

/// Sends one batch through the Rust retry task; each attempt is one guarded POST.
fn send_batch<J: Js>(js: J, hooks: J::Value, values: [J::Value; 3]) -> JsResult<J> {
    promise(js, move |scope| async move {
        freeze(js, scope.wait_result(start_send(js, hooks, values)).await?)
    })
}

/// The admitted send's frozen task result, or the frozen refusal.
fn start_send<J: Js>(js: J, hooks: J::Value, [options, batch, signal]: [J::Value; 3]) -> JsResult<J> {
    let admit = js.record(&[
        ("count", js.get(&batch, "count")?),
        ("maxBatchEvents", js.get(&options, "maxBatchEvents")?),
    ])?;
    if !js.truthy(&runtime_policy(js, &hooks, ("fetch.admit", admit), &[])?) {
        return freeze(
            js,
            js.record(&[("accepted", js.boolean(false)), ("retryable", js.boolean(false))])?,
        );
    }
    let id = js.get(&batch, "id")?;
    let body = js.stringify(js.get(&batch, "value")?)?;
    let mut input = vec![("id", id.clone()), ("body", body.clone())];
    for key in ["maxBatchBytes", "maxAttempts", "baseDelayMs", "maxDelayMs"] {
        input.push((key, js.get(&options, key)?));
    }
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("options", options),
        ("id", id),
        ("body", body),
        ("signal", signal.clone()),
    ])?;
    let callbacks = send_callbacks(js, &state)?;
    let runtime = js.call(&hooks, "requireRuntime", &[])?;
    let task = js.call(
        &runtime,
        "task",
        &[js.string("fetch.send"), js.record(&input)?, callbacks, signal],
    )?;
    Ok(task)
}

/// The retry task's effects: one attempt, `Retry-After` dates, jitter and the injected delay.
fn send_callbacks<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let attempt = bind_callback(js, state, move |[state, _, effect_signal]| {
        send_attempt(js, &state, effect_signal)
    })?;
    let parse = js.function(move |[value, _, _]| js.call(&js.global_value("Date")?, "parse", &[value]))?;
    let random = bind_callback(js, state, move |[state, _, _]| {
        let value = js.call(&js.get(&state, "options")?, "random", &[])?;
        Ok(
            if js.numeric(&value).is_some_and(f64::is_finite) && js.type_of(&value) == Type::Number {
                value
            } else {
                js.null()
            },
        )
    })?;
    let delay = bind_callback(js, state, move |[state, value, _]| {
        let milliseconds = if js.type_of(&value) == Type::Null {
            js.number(f64::NAN)
        } else {
            value
        };
        js.call(
            &js.get(&state, "options")?,
            "delay",
            &[milliseconds, js.get(&state, "signal")?],
        )
    })?;
    let mut entries = Vec::new();
    for (name, callback) in [
        ("attempt", attempt),
        ("parseDate", parse),
        ("random", random),
        ("delay", delay),
    ] {
        entries.push(js.array(&[js.string(name), callback])?);
    }
    js.new_instance("Map", &[js.array(&entries)?])
}

fn send_attempt<J: Js>(js: J, state: &J::Value, signal: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let options = js.get(state, "options")?;
    let request = hook(
        js,
        &hooks,
        "combinedSignal",
        &[signal.clone(), js.get(&options, "requestTimeoutMs")?],
    )?;
    let state = state.clone();
    promise(js, move |scope| async move {
        let outcome = attempt(js, &scope, &state, &request).await;
        js.call(&request, "clear", &[])?;
        let error = match outcome {
            Ok(result) => return Ok(result),
            Err(error) => js.caught(error)?,
        };
        if js.truthy(&js.get(&signal, "aborted")?) {
            let reason = js.get(&signal, "reason")?;
            return Err(js.throw(if js.nullish(&reason) { error } else { reason }));
        }
        let range = js.is_instance(&error, &js.global_value("RangeError")?)?;
        js.record(&[("kind", js.string(if range { "reject" } else { "network" }))])
    })
}

async fn attempt<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, request: &J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let options = js.get(state, "options")?;
    let signal = js.get(request, "signal")?;
    let headers = js.object()?;
    js.spread(&headers, js.get(&options, "headers")?)?;
    js.set(&headers, "content-type", &js.string("application/json"))?;
    js.set(&headers, "idempotency-key", &js.get(state, "id")?)?;
    let init = js.record(&[
        ("method", js.string("POST")),
        ("headers", headers),
        ("body", js.get(state, "body")?),
        ("redirect", js.string("manual")),
        ("signal", signal.clone()),
    ])?;
    let endpoint = js.get(&options, "endpoint")?;
    let fetched = js.invoke(&js.get(&options, "fetch")?, &js.undefined(), &[endpoint.clone(), init])?;
    let resolved = js.call(&js.global_value("Promise")?, "resolve", &[fetched])?;
    let guard = js.record(&[("hooks", hooks.clone()), ("signal", signal.clone())])?;
    let settle = bind_callback(js, &guard, move |[guard, response, _]| {
        if js.truthy(&js.get(&js.get(&guard, "signal")?, "aborted")?) {
            hook(
                js,
                &js.get(&guard, "hooks")?,
                "cancelBody",
                std::slice::from_ref(&response),
            )?;
        }
        Ok(response)
    })?;
    let chained = js.call(&resolved, "then", &[settle])?;
    let response = scope
        .wait_result(hook(js, &hooks, "raceAbort", &[chained, signal.clone()]))
        .await?;
    let status = js.get(&response, "status")?;
    let facts = js.record(&[
        ("status", status.clone()),
        ("redirected", js.get(&response, "redirected")?),
        ("type", js.get(&response, "type")?),
        ("url", js.get(&response, "url")?),
        ("endpoint", js.get(&endpoint, "href")?),
    ])?;
    let kind = runtime_policy(js, &hooks, ("fetch.response", facts), &[])?;
    let label = js.text(&kind).unwrap_or_default();
    if label == "read" {
        let text = scope
            .wait_result(hook(js, &hooks, "boundedText", &[response, options, signal]))
            .await?;
        return js.record(&[("kind", kind), ("body", text)]);
    }
    let result = js.record(&[("kind", kind)])?;
    if label == "retry" {
        js.define(&result, "status", &status)?;
        let retry = js.call(&js.get(&response, "headers")?, "get", &[js.string("retry-after")])?;
        js.define(&result, "retryAfter", &retry)?;
        js.define(&result, "now", &js.call(&options, "now", &[])?)?;
    }
    scope.wait_result(hook(js, &hooks, "cancelBody", &[response])).await?;
    Ok(result)
}

/// The recommended runtime exporter plugin: inert until core exports a delivery batch.
fn plugin<J: Js>(js: J, hooks: J::Value, options: &J::Value) -> JsResult<J> {
    let id = exporter_id(js, &hooks, options)?;
    let captured = resolve_options(js, &hooks, options)?;
    let state = js.record(&[("hooks", hooks.clone()), ("options", captured)])?;
    let export = bind_callback(js, &state, move |[state, batch, signal]| {
        plugin_export(js, state, batch, signal)
    })?;
    let definition = js.record(&[
        ("id", id),
        ("supportedBoundaries", js.array(&[js.string("remote-acknowledged")])?),
        ("export", export),
    ])?;
    hook(js, &hooks, "defineObservationExporter", &[definition])
}

fn plugin_export<J: Js>(js: J, state: J::Value, batch: J::Value, signal: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let length = |key: &str| -> JsResult<J, f64> {
            Ok(js
                .numeric(&js.get(&js.get(&batch, key)?, "length")?)
                .unwrap_or_default())
        };
        let count = js.number(length("events")? + length("runRecords")?);
        let shape = js.record(&[
            ("id", js.get(&batch, "id")?),
            ("count", count),
            ("value", batch.clone()),
        ])?;
        let values = [js.get(&state, "options")?, shape, signal];
        let result = scope
            .wait_result(start_send(js, js.get(&state, "hooks")?, values))
            .await?;
        let accepted = js.truthy(&js.get(&result, "accepted")?);
        let output = js.record(&[
            ("batchId", js.get(&batch, "id")?),
            (
                "acceptedEventIds",
                accepted_ids(js, accepted, &js.get(&batch, "events")?, "eventId")?,
            ),
            (
                "acceptedRunIds",
                accepted_ids(js, accepted, &js.get(&batch, "runRecords")?, "runId")?,
            ),
        ])?;
        freeze(js, output)
    })
}

fn accepted_ids<J: Js>(js: J, accepted: bool, list: &J::Value, key: &str) -> JsResult<J> {
    if !accepted {
        return js.array(&[]);
    }
    let values = js
        .elements(list)?
        .iter()
        .map(|item| js.get(item, key))
        .collect::<Result<Vec<_>, _>>()?;
    js.array(&values)
}

/// Starts one flush under the storage borrow and hands it to the Edge host's `waitUntil`.
fn wait_until<J: Js>(js: J, hooks: &J::Value, [observation, wait, signal]: [J::Value; 3]) -> JsResult<J> {
    if !is_function(js, &wait) {
        return Err(js.error("TypeError", "waitUntil must be a function"));
    }
    let runtime = js.call(hooks, "requireRuntime", &[])?;
    let (effect, _owner) = js.scoped_function(move |_| {
        let pending = js.call(&observation, "flush", std::slice::from_ref(&signal))?;
        js.invoke(&wait, &js.undefined(), std::slice::from_ref(&pending))?;
        Ok(pending)
    })?;
    js.call(&runtime, "borrow", &[js.string("waitUntil"), effect])
}
