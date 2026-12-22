use super::otel_bridge_spans as spans;
use super::{Js, JsResult, callback::bind_callback};
use crate::observability::companion::otel;
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: J::Value, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match js.text(&method).as_deref() {
        Some("createBridge") => super::otel_bridge::create(js, hooks, js.get(&args, "0")?),
        _ => Err(js.error("TypeError", "Unknown OpenTelemetry lifecycle operation")),
    }
}

pub(super) fn diagnostic_recorder<J: Js>(
    js: J,
    hooks: J::Value,
    options: J::Value,
    diagnostics: J::Value,
) -> JsResult<J> {
    let data = js.record(&[("options", options), ("diagnostics", diagnostics), ("hooks", hooks)])?;
    bind_callback(js, &data, move |[data, error, _]| {
        let hooks = js.get(&data, "hooks")?;
        let diagnostics = js.get(&data, "diagnostics")?;
        let source = js.call(&hooks, "safeErrorRecord", &[error])?;
        let code = js.get(&source, "code")?;
        let message = otel::diagnostic_message(js.text(&code).as_deref());
        let safe = js.record(&[("type", js.get(&source, "type")?), ("message", js.string(message))])?;
        let code = js.get(&source, "code")?;
        if !js.is_undefined(&code) {
            js.define(&safe, "code", &js.get(&source, "code")?)?;
        }
        let safe = js.call(&hooks, "deepFreeze", &[safe])?;
        let length = js.call(&diagnostics, "push", from_ref(&safe))?;
        if js
            .numeric(&length)
            .is_some_and(|len| len > f64::from(otel::MAX_DIAGNOSTICS))
        {
            js.call(&diagnostics, "shift", &[])?;
        }
        let options = js.get(&data, "options")?;
        if let Err(error) = borrow(js, &hooks, "otelDiagnostic", move || {
            js.opt_call(&options, "onDiagnostic", from_ref(&safe))
        }) {
            js.caught(error)?;
        }
        Ok(js.undefined())
    })
}

pub(super) fn finish_span<J: Js>(js: J, hooks: &J::Value, states: &J::Value, state: &J::Value) -> JsResult<J> {
    if js.truthy(&js.get(state, "finished")?) || js.is_undefined(&js.get(state, "endRequested")?) {
        return Ok(js.undefined());
    }
    js.set(state, "finished", &js.boolean(true))?;
    js.call(states, "delete", &[js.get(state, "sdkSpanId")?])?;
    let request = js.get(state, "endRequested")?;
    let status = js.get(&request, "status")?;
    let success = js.equal(&status, &js.string("success"));
    let state_handle = state.clone();
    let status_request = request.clone();
    let result = borrow(js, hooks, "otelSetStatus", move || {
        let code = otel::completion_code(success);
        let output = js.record(&[("code", js.number(f64::from(code)))])?;
        if !success {
            js.define(&output, "message", &js.get(&status_request, "status")?)?;
        }
        js.call(&js.get(&state_handle, "span")?, "setStatus", &[output])
    });
    let mut failure = result
        .err()
        .map(|error| js.caught(error))
        .transpose()?
        .unwrap_or_else(|| js.undefined());
    let state_handle = state.clone();
    let result = borrow(js, hooks, "otelEndSpan", move || {
        let date = js.new_instance("Date", &[js.get(&request, "endedAt")?])?;
        js.call(&js.get(&state_handle, "span")?, "end", &[date])
    });
    if let Err(error) = result {
        let error = js.caught(error)?;
        if js.nullish(&failure) {
            failure = error;
        }
    }
    if !js.is_undefined(&failure) {
        return Err(js.throw(failure));
    }
    Ok(js.undefined())
}

fn borrow<J: Js>(js: J, hooks: &J::Value, name: &str, invoke: impl Fn() -> JsResult<J> + 'static) -> JsResult<J> {
    let (effect, _owner) = js.scoped_function(move |_| invoke())?;
    let runtime = js.call(hooks, "requireRuntime", &[])?;
    js.call(&runtime, "borrow", &[js.string(name), effect])
}

pub(super) fn open_span<J: Js>(js: J, hooks: J::Value, input: J::Value, ctx: J::Value) -> JsResult<J> {
    let initial = spans::initial_span(js, &hooks, &input)?;
    let states = js.get(&ctx, "states")?;
    let parent = spans::explicit_parent(js, &hooks, &input, &states)?;
    let tracer = js.get(&js.get(&ctx, "options")?, "tracer")?;
    let start = js.get(&tracer, "startSpan")?;
    let name = js.get(&initial, "name")?;
    let options = js.record(&[
        ("kind", js.get(&initial, "kind")?),
        ("attributes", js.get(&initial, "attributes")?),
        ("startTime", js.new_instance("Date", &[js.get(&input, "startedAt")?])?),
        ("root", js.boolean(js.is_undefined(&js.get(&input, "parent")?))),
    ])?;
    let span = js.invoke(&start, &tracer, &[name, options, parent.clone()])?;
    let span_context = checked_context(js, &hooks, (&input, &states), &span)?;
    let correlation = correlation(js, &hooks, &input, &span_context)?;
    let trace = js.get(&hooks, "trace")?;
    let context = js.call(&trace, "setSpan", &[parent, span.clone()])?;
    let id = js.get(&span_context, "spanId")?;
    let state = js.record(&[
        ("span", span),
        ("spanContext", span_context.clone()),
        ("context", context),
        ("sdkSpanId", id.clone()),
        ("terminalSeen", js.boolean(false)),
        ("finished", js.boolean(false)),
    ])?;
    js.call(&states, "set", &[id, state.clone()])?;
    let traceparent = spans::traceparent(js, &hooks, &span_context)?;
    let data = js.record(&[
        ("ctx", ctx),
        ("state", state),
        ("hooks", hooks),
        ("ended", js.boolean(false)),
    ])?;
    let end = bind_callback(js, &data, move |[data, status, ended_at]| {
        end_span(js, &data, status, ended_at)
    })?;
    let result = js.record(&[("correlation", correlation), ("traceparent", traceparent), ("end", end)])?;
    js.call(&js.global_value("Object")?, "freeze", &[result])
}

fn correlation<J: Js>(js: J, hooks: &J::Value, input: &J::Value, span_context: &J::Value) -> JsResult<J> {
    let parent_id = js.opt_get(&js.get(input, "parent")?, "spanId")?;
    let base = js.record(&[
        ("traceId", js.get(span_context, "traceId")?),
        ("spanId", js.get(span_context, "spanId")?),
        (
            "parentSpanId",
            if js.nullish(&parent_id) { js.null() } else { parent_id },
        ),
        ("runId", js.get(input, "runId")?),
    ])?;
    js.spread(&base, js.get(input, "correlation")?)?;
    js.call(hooks, "freezeCorrelation", &[base])
}

fn checked_context<J: Js>(
    js: J,
    hooks: &J::Value,
    (input, states): (&J::Value, &J::Value),
    span: &J::Value,
) -> JsResult<J> {
    let context = match js.call(span, "spanContext", &[]) {
        Ok(value) => value,
        Err(error) => {
            let original = js.caught(error)?;
            ignore_end(js, span)?;
            return Err(js.throw(original));
        }
    };
    let valid = js.truthy(&js.call(hooks, "isSpanContextValid", from_ref(&context))?)
        && js.truthy(&js.call(hooks, "isTraceId", &[js.get(&context, "traceId")?])?)
        && js.truthy(&js.call(hooks, "isSpanId", &[js.get(&context, "spanId")?])?)
        && valid_flags(js, &context)?;
    let connected = valid
        && (js.is_undefined(&js.get(input, "parent")?)
            || js.equal(
                &js.get(&context, "traceId")?,
                &js.get(&js.get(input, "parent")?, "traceId")?,
            ));
    if !connected || js.truthy(&js.call(states, "has", &[js.get(&context, "spanId")?])?) {
        ignore_end(js, span)?;
        let ctor = js.get(hooks, "OpenTelemetryBridgeError")?;
        let error = js.construct(
            &ctor,
            &[js.string("supplied tracer returned an invalid or disconnected span context")],
        )?;
        return Err(js.throw(error));
    }
    Ok(context)
}

fn valid_flags<J: Js>(js: J, context: &J::Value) -> JsResult<J, bool> {
    let flags = || js.get(context, "traceFlags");
    let number = |value| {
        js.global_call("Number", &[value])
            .map(|value| js.numeric(&value).unwrap_or(f64::NAN))
    };
    let integer = js.numeric(&flags()?).is_some_and(|value| value.fract() == 0.0);
    Ok(integer && number(flags()?)? >= 0.0 && number(flags()?)? <= 255.0)
}

fn ignore_end<J: Js>(js: J, span: &J::Value) -> JsResult<J, ()> {
    if let Err(error) = js.call(span, "end", &[]) {
        js.caught(error)?;
    }
    Ok(())
}

fn end_span<J: Js>(js: J, data: &J::Value, status: J::Value, ended_at: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(data, "ended")?) {
        return Ok(js.undefined());
    }
    js.set(data, "ended", &js.boolean(true))?;
    let state = js.get(data, "state")?;
    let request = js.record(&[("status", status), ("endedAt", ended_at)])?;
    js.set(&state, "endRequested", &request)?;
    if js.truthy(&js.get(&state, "terminalSeen")?) {
        return finish_handle(js, data, true);
    }
    let task = bind_callback(js, data, move |[data, _, _]| finish_handle(js, &data, false))?;
    js.microtask(&task)?;
    Ok(js.undefined())
}

fn finish_handle<J: Js>(js: J, data: &J::Value, propagate: bool) -> JsResult<J> {
    let ctx = js.get(data, "ctx")?;
    let result = finish_span(
        js,
        &js.get(data, "hooks")?,
        &js.get(&ctx, "states")?,
        &js.get(data, "state")?,
    );
    if let Err(error) = result {
        let error = js.caught(error)?;
        js.call(&ctx, "recordDiagnostic", from_ref(&error))?;
        if propagate {
            return Err(js.throw(error));
        }
    }
    Ok(js.undefined())
}
