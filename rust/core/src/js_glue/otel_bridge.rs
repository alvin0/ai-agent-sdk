//! `createOpenTelemetryBridge`: option checks, metric instruments, the guarded `openSpan` port and
//! the `otel` observation processor that maps each event onto spans, metrics and logs.

use super::node_observation::runtime_policy;
use super::otel_bridge_spans::{apply_span_event, emit_log, plain_object, status_attributes};
use super::otel_lifecycle::{diagnostic_recorder, finish_span, open_span};
use super::{Js, JsResult, Type, callback::bind_callback};

const SINKS: [(&str, bool, &str, &str); 10] = [
    ("sdkModelDuration", true, "ai_agent_sdk.model.call.duration", "ms"),
    (
        "sdkProviderDuration",
        true,
        "ai_agent_sdk.provider.attempt.duration",
        "ms",
    ),
    ("sdkToolDuration", true, "ai_agent_sdk.tool.call.duration", "ms"),
    ("sdkTokenUsage", false, "ai_agent_sdk.token.usage", "{token}"),
    ("sdkUsageCoverage", false, "ai_agent_sdk.usage.coverage", "{call}"),
    ("sdkProviderRetry", false, "ai_agent_sdk.provider.retry", "{retry}"),
    ("genAiClientDuration", true, "gen_ai.client.operation.duration", "s"),
    ("genAiTokenUsage", true, "gen_ai.client.token.usage", "{token}"),
    ("genAiAgentDuration", true, "gen_ai.invoke_agent.duration", "s"),
    ("genAiToolDuration", true, "gen_ai.execute_tool.duration", "s"),
];

fn effect<J: Js>(js: J, hooks: &J::Value, name: &str, callback: J::Value) -> JsResult<J> {
    let facts = js.record(&[("effect", js.string(name))])?;
    runtime_policy(js, hooks, ("otel.effect", facts), &[callback])
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn has_method<J: Js>(js: J, target: &J::Value, key: &str) -> JsResult<J, bool> {
    Ok(js.type_of(&js.opt_get(target, key)?) == Type::Function)
}

fn validate<J: Js>(js: J, options: &J::Value) -> JsResult<J, ()> {
    if !has_method(js, &js.opt_get(options, "tracer")?, "startSpan")? {
        return Err(js.error("TypeError", "OpenTelemetry bridge requires a tracer"));
    }
    let meter = js.opt_get(options, "meter")?;
    if !has_method(js, &meter, "createHistogram")? || !has_method(js, &meter, "createCounter")? {
        return Err(js.error("TypeError", "OpenTelemetry bridge requires a meter"));
    }
    let content = js.get(options, "content")?;
    let policy = if js.nullish(&content) {
        Some("none".to_owned())
    } else {
        js.text(&content)
    };
    let known = js.type_of(&content) == Type::String || js.nullish(&content);
    if !known || !matches!(policy.as_deref(), Some("none" | "metadata" | "redacted" | "full")) {
        return Err(js.error("TypeError", "OpenTelemetry bridge content policy is invalid"));
    }
    let logger = js.get(options, "logger")?;
    if !js.is_undefined(&logger) && !has_method(js, &logger, "emit")? {
        return Err(js.error("TypeError", "OpenTelemetry bridge logger is invalid"));
    }
    Ok(())
}

fn metric_sinks<J: Js>(js: J, meter: &J::Value) -> JsResult<J> {
    let sinks = js.object()?;
    for (key, histogram, name, unit) in SINKS {
        let method = if histogram { "createHistogram" } else { "createCounter" };
        let sink = js.call(
            meter,
            method,
            &[js.string(name), js.record(&[("unit", js.string(unit))])?],
        )?;
        js.set(&sinks, key, &sink)?;
    }
    Ok(sinks)
}

pub(super) fn create<J: Js>(js: J, hooks: J::Value, options: J::Value) -> JsResult<J> {
    validate(js, &options)?;
    let states = js.new_instance("Map", &[])?;
    let diagnostics = js.array(&[])?;
    let record = diagnostic_recorder(js, hooks.clone(), options.clone(), diagnostics.clone())?;
    let ctx = js.record(&[("options", options), ("states", states), ("recordDiagnostic", record)])?;
    let data = js.record(&[("hooks", hooks.clone()), ("ctx", ctx)])?;
    let instruments = bind_callback(js, &data, move |[data, _, _]| {
        let meter = js.get(&js.get(&js.get(&data, "ctx")?, "options")?, "meter")?;
        js.set(&data, "sinks", &metric_sinks(js, &meter)?)?;
        Ok(js.undefined())
    })?;
    effect(js, &hooks, "instruments", instruments)?;
    let open = bind_callback(js, &data, move |[data, input, _]| guarded(js, &data, "openSpan", input))?;
    let transform = bind_callback(js, &data, move |[data, event, _]| {
        guarded(js, &data, "transform", event.clone())?;
        Ok(event)
    })?;
    let processor = freeze(js, js.record(&[("id", js.string("otel")), ("transform", transform)])?)?;
    let list = js.record(&[("list", diagnostics)])?;
    let read = bind_callback(js, &list, move |[list, _, _]| {
        let copy = js.call(&js.global_value("Array")?, "from", &[js.get(&list, "list")?])?;
        js.call(&js.get(&list, "hooks")?, "deepFreeze", &[copy])
    })?;
    js.define(&list, "hooks", &hooks)?;
    freeze(
        js,
        js.record(&[("openSpan", open), ("processor", processor), ("diagnostics", read)])?,
    )
}

/// Runs one bridge effect under the policy, recording a failure as a diagnostic before rethrowing.
fn guarded<J: Js>(js: J, data: &J::Value, name: &'static str, input: J::Value) -> JsResult<J> {
    let hooks = js.get(data, "hooks")?;
    let ctx = js.get(data, "ctx")?;
    let slot = js.record(&[("data", data.clone()), ("input", input)])?;
    let run = bind_callback(js, &slot, move |[slot, _, _]| {
        let (data, input) = (js.get(&slot, "data")?, js.get(&slot, "input")?);
        let (hooks, ctx) = (js.get(&data, "hooks")?, js.get(&data, "ctx")?);
        if name == "openSpan" {
            js.set(&slot, "result", &open_span(js, hooks, input, ctx)?)?;
        } else {
            transform(js, &hooks, (&ctx, &js.get(&data, "sinks")?), &input)?;
        }
        Ok(js.undefined())
    })?;
    match effect(js, &hooks, name, run) {
        Ok(_) => js.get(&slot, "result"),
        Err(error) => {
            let error = js.caught(error)?;
            js.call(&ctx, "recordDiagnostic", std::slice::from_ref(&error))?;
            Err(js.throw(error))
        }
    }
}

fn transform<J: Js>(
    js: J,
    hooks: &J::Value,
    (ctx, sinks): (&J::Value, &J::Value),
    event: &J::Value,
) -> JsResult<J, ()> {
    let states = js.get(ctx, "states")?;
    let options = js.get(ctx, "options")?;
    let state = js.call(&states, "get", &[js.get(&js.get(event, "correlation")?, "spanId")?])?;
    if !js.is_undefined(&state) {
        let full = js.text(&js.get(&options, "content")?).as_deref() == Some("full");
        apply_span_event(js, hooks, (&state, event), full)?;
        match js.text(&js.get(event, "phase")?).as_deref() {
            Some("end") => {
                js.set(&state, "terminalSeen", &js.boolean(true))?;
                finish_span(js, hooks, &states, &state)?;
            }
            Some("point") => {
                let attributes = status_attributes(js, hooks, event)?;
                let at = js.new_instance("Date", &[js.get(event, "occurredAt")?])?;
                js.call(
                    &js.get(&state, "span")?,
                    "addEvent",
                    &[js.get(event, "name")?, attributes, at],
                )?;
            }
            _ => {}
        }
    }
    record_metrics(js, hooks, sinks, event)?;
    emit_log(js, hooks, (&js.get(&options, "logger")?, event), &states)
}

fn record_metrics<J: Js>(js: J, hooks: &J::Value, sinks: &J::Value, event: &J::Value) -> JsResult<J, ()> {
    let source = js.get(event, "data")?;
    let error = js.get(&source, "error")?;
    let code = if plain_object(js, &error)? {
        js.get(&error, "code")?
    } else {
        js.undefined()
    };
    let data = js.object()?;
    for key in ["durationMs", "provider", "operation", "status", "executionMode"] {
        js.set(&data, key, &js.get(&source, key)?)?;
    }
    js.set(&data, "error", &js.record(&[("code", code)])?)?;
    let name = js.get(event, "name")?;
    let phase = js.get(event, "phase")?;
    let usage = matches!(js.text(&name).as_deref(), Some("sdk.model.call" | "sdk.agent.run"));
    if usage && js.text(&phase).as_deref() == Some("end") {
        for key in ["reported", "usageReport", "usage", "coverage"] {
            js.set(&data, key, &js.get(&source, key)?)?;
        }
    }
    let fields = js.record(&[("name", name), ("phase", phase), ("data", data)])?;
    for entry in js.elements(&runtime_policy(js, hooks, ("otel.metrics", fields), &[])?)? {
        let sink = js.get(sinks, &js.text(&js.get(&entry, "sink")?).unwrap_or_default())?;
        let method = if js.text(&js.get(&entry, "method")?).as_deref() == Some("add") {
            "add"
        } else {
            "record"
        };
        js.call(
            &sink,
            method,
            &[js.get(&entry, "value")?, js.get(&entry, "attributes")?],
        )?;
    }
    Ok(())
}
