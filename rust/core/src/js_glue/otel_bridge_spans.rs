//! OpenTelemetry span and log mapping: initial span facts, parent contexts, span event attributes
//! and log records, each decided by the Rust OTel policy.

use super::node_observation::runtime_policy;
use super::{Js, JsResult, Type, callback::bind_callback};

pub(super) fn initial_span<J: Js>(js: J, hooks: &J::Value, input: &J::Value) -> JsResult<J> {
    let facts = js.record(&[("name", js.get(input, "name")?), ("runId", js.get(input, "runId")?)])?;
    runtime_policy(js, hooks, ("otel.initial", facts), &[])
}

/// The caller's parent: an owned span's context, else a sampled remote context, else the root.
pub(super) fn explicit_parent<J: Js>(js: J, hooks: &J::Value, input: &J::Value, states: &J::Value) -> JsResult<J> {
    let parent = js.get(input, "parent")?;
    if js.is_undefined(&parent) {
        return js.get(hooks, "ROOT_CONTEXT");
    }
    context_for(js, hooks, &parent, states)
}

fn context_for<J: Js>(js: J, hooks: &J::Value, ids: &J::Value, states: &J::Value) -> JsResult<J> {
    let owned = js.call(states, "get", &[js.get(ids, "spanId")?])?;
    if !js.is_undefined(&owned) {
        return js.get(&owned, "context");
    }
    let flags = js.get(&js.get(hooks, "TraceFlags")?, "SAMPLED")?;
    let context = js.record(&[
        ("traceId", js.get(ids, "traceId")?),
        ("spanId", js.get(ids, "spanId")?),
        ("traceFlags", flags),
        ("isRemote", js.boolean(false)),
    ])?;
    js.call(
        &js.get(hooks, "trace")?,
        "setSpanContext",
        &[js.get(hooks, "ROOT_CONTEXT")?, context],
    )
}

pub(super) fn traceparent<J: Js>(js: J, hooks: &J::Value, context: &J::Value) -> JsResult<J> {
    let facts = js.record(&[
        ("traceId", js.get(context, "traceId")?),
        ("spanId", js.get(context, "spanId")?),
        ("traceFlags", js.get(context, "traceFlags")?),
    ])?;
    runtime_policy(js, hooks, ("otel.traceparent", facts), &[])
}

/// A non-null, non-array object.
pub(super) fn plain_object<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(js.type_of(value) == Type::Object && !js.is_array(value)?)
}

fn status_fields<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    let error = js.get(data, "error")?;
    let (code, kind) = if plain_object(js, &error)? {
        (js.get(&error, "code")?, js.get(&error, "type")?)
    } else {
        (js.undefined(), js.undefined())
    };
    let error = js.record(&[("code", code), ("type", kind)])?;
    js.record(&[("status", js.get(data, "status")?), ("error", error)])
}

pub(super) fn status_attributes<J: Js>(js: J, hooks: &J::Value, event: &J::Value) -> JsResult<J> {
    let facts = js.record(&[("data", status_fields(js, &js.get(event, "data")?)?)])?;
    runtime_policy(js, hooks, ("otel.status", facts), &[])
}

fn copy<J: Js>(js: J, target: &J::Value, data: &J::Value, keys: &[&str]) -> JsResult<J, ()> {
    for key in keys {
        js.set(target, key, &js.get(data, key)?)?;
    }
    Ok(())
}

fn span_fields<J: Js>(js: J, event: &J::Value) -> JsResult<J> {
    let data = js.get(event, "data")?;
    let attributes = status_fields(js, &data)?;
    let name = js.get(event, "name")?;
    let label = js.text(&name).unwrap_or_default();
    match label.as_str() {
        "sdk.agent.run" => copy(js, &attributes, &data, &["agentId"])?,
        "sdk.model.call" => {
            copy(js, &attributes, &data, &["provider", "model"])?;
            if js.text(&js.get(event, "phase")?).as_deref() == Some("end") {
                copy(js, &attributes, &data, &["reported", "usageReport", "usage"])?;
            }
        }
        "sdk.provider.attempt" => copy(
            js,
            &attributes,
            &data,
            &["provider", "model", "method", "origin", "httpStatus"],
        )?,
        "sdk.tool.call" => copy(js, &attributes, &data, &["toolName", "name"])?,
        _ => {}
    }
    let source = js.get(event, "correlation")?;
    let correlation = js.record(&[("conversationId", js.get(&source, "conversationId")?)])?;
    if label == "sdk.tool.call" {
        js.define(&correlation, "toolCallId", &js.get(&source, "toolCallId")?)?;
    }
    js.record(&[
        ("eventId", js.get(event, "eventId")?),
        ("name", name),
        ("phase", js.get(event, "phase")?),
        ("sequence", js.get(event, "sequence")?),
        ("data", attributes),
        ("correlation", correlation),
    ])
}

/// Renames the span and sets the attributes the policy derives from one event.
pub(super) fn apply_span_event<J: Js>(
    js: J,
    hooks: &J::Value,
    (state, event): (&J::Value, &J::Value),
    allow: bool,
) -> JsResult<J, ()> {
    let facts = js.record(&[("event", span_fields(js, event)?), ("allowContent", js.boolean(allow))])?;
    let dispatch = bind_callback(js, event, move |[event, kind, input]| {
        if js.text(&kind).as_deref() == Some("render") {
            render(js, &event, &input)
        } else {
            url_parts(js, input)
        }
    })?;
    let result = runtime_policy(js, hooks, ("otel.span", facts), &[dispatch])?;
    let span = js.get(state, "span")?;
    let name = js.get(&result, "name")?;
    if !js.is_undefined(&name) {
        js.call(&span, "updateName", &[name])?;
    }
    js.call(&span, "setAttributes", &[js.get(&result, "attributes")?])?;
    Ok(())
}

fn render<J: Js>(js: J, event: &J::Value, input: &J::Value) -> JsResult<J> {
    let key = js.text(&js.get(input, "key")?).unwrap_or_default();
    let value = js.get(&js.get(event, "data")?, &key)?;
    let last = js.truthy(&js.get(input, "last")?);
    if js.is_undefined(&value) || (js.type_of(&value) == Type::Null && !last) {
        return Ok(js.null());
    }
    let text = if js.type_of(&value) == Type::String {
        value
    } else {
        js.stringify(value)?
    };
    js.record(&[("value", text)])
}

fn url_parts<J: Js>(js: J, input: J::Value) -> JsResult<J> {
    let url = match js.new_instance("URL", &[input]) {
        Ok(url) => url,
        Err(error) => {
            js.caught(error)?;
            return Ok(js.null());
        }
    };
    let protocol = js.get(&url, "protocol")?;
    let scheme = js.call(&protocol, "slice", &[js.number(0.0), js.number(-1.0)])?;
    let parts = js.record(&[("hostname", js.get(&url, "hostname")?), ("scheme", scheme)])?;
    let port = js.get(&url, "port")?;
    if !js.text(&port).unwrap_or_default().is_empty() {
        js.define(&parts, "port", &js.global_call("Number", &[port])?)?;
    }
    Ok(parts)
}

/// Emits the event's projected log record through the caller's logger, when it has one.
pub(super) fn emit_log<J: Js>(
    js: J,
    hooks: &J::Value,
    (logger, event): (&J::Value, &J::Value),
    states: &J::Value,
) -> JsResult<J, ()> {
    if js.is_undefined(logger) {
        return Ok(());
    }
    let log = js.call(hooks, "projectLog", std::slice::from_ref(event))?;
    if js.is_undefined(&log) {
        return Ok(());
    }
    let correlation = js.get(event, "correlation")?;
    let data = js.record(&[
        ("level", js.get(&log, "level")?),
        ("message", js.get(&log, "message")?),
        ("fields", js.object()?),
    ])?;
    let facts = js.record(&[
        ("name", js.get(event, "name")?),
        ("eventId", js.get(&log, "eventId")?),
        ("correlation", js.record(&[("runId", js.get(&correlation, "runId")?)])?),
        ("data", data),
    ])?;
    let projected = runtime_policy(js, hooks, ("otel.log", facts), &[])?;
    if js.type_of(&projected) == Type::Null {
        return Ok(());
    }
    let context = context_for(js, hooks, &correlation, states)?;
    let enabled = js.record(&[
        ("context", context.clone()),
        ("severityNumber", js.get(&projected, "severityNumber")?),
        ("eventName", js.get(&projected, "eventName")?),
    ])?;
    if js.equal(&js.opt_call(logger, "enabled", &[enabled])?, &js.boolean(false)) {
        return Ok(());
    }
    let record = js.object()?;
    js.spread(&record, projected.clone())?;
    let attributes = js.object()?;
    js.spread(&attributes, js.get(&log, "fields")?)?;
    js.spread(&attributes, js.get(&projected, "attributes")?)?;
    js.set(&record, "attributes", &attributes)?;
    js.set(
        &record,
        "timestamp",
        &js.new_instance("Date", &[js.get(event, "occurredAt")?])?,
    )?;
    js.set(&record, "context", &context)?;
    js.call(logger, "emit", &[record])?;
    Ok(())
}
