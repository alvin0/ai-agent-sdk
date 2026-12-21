use super::{Js, JsResult, callback, deep_freeze, iterable, leaf_effect};
use serde_json::{Value, json};
use std::cell::Cell;

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let kind = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let receiver = js.get_static(args, "1")?;
    let input = js.get_static(args, "2")?;
    if kind == "memory" {
        memory(js, receiver, input)
    } else {
        test(js, receiver, input, js.get_static(args, "3")?)
    }
}

fn memory<J: Js>(js: J, receiver: J::Value, input: J::Value) -> JsResult<J> {
    let id = policy(js, "memoryExporterId", &leaf_effect::encode(js, input)?)?;
    let boundaries = default_boundaries(js)?;
    js.spread(
        &receiver,
        js.record_static(&[("id", id), ("supportedBoundaries", boundaries)])?,
    )?;
    let state = js.record_static(&[("events", js.array(&[])?), ("batches", js.array(&[])?)])?;
    callback::bind_callback(js, &state, move |[state, operation, args]| {
        let events = js.get_static(&state, "events")?;
        let batches = js.get_static(&state, "batches")?;
        match js.text(&operation).as_deref() {
            Some("export") => {
                let batch = js.get_static(&args, "0")?;
                js.call_static(&batches, "push", std::slice::from_ref(&batch))?;
                let values = iterable::collect(js, &js.get_static(&batch, "events")?)?;
                let push = js.get_static(&events, "push")?;
                js.call_static(&js.global_value("Reflect")?, "apply", &[push, events, values])?;
                ack(js, &batch, js.boolean(false), js.boolean(false))
            }
            Some("events") => deep_freeze::freeze(js, iterable::collect(js, &events)?),
            Some("batches") => deep_freeze::freeze(js, iterable::collect(js, &batches)?),
            Some("clear") => {
                js.set_static(&events, "length", &js.number(0.0))?;
                js.set_static(&batches, "length", &js.number(0.0))?;
                Ok(js.undefined())
            }
            _ => Err(js.error("TypeError", "Unknown memory exporter operation")),
        }
    })
}

fn test<J: Js>(js: J, receiver: J::Value, options: J::Value, random_id: J::Value) -> JsResult<J> {
    let id = js.get_static(&options, "id")?;
    let id = if js.nullish(&id) {
        let random = callback::call_sync(js, "exporterId", || js.invoke(&random_id, &js.undefined(), &[]))?;
        js.call_static(&js.string("test-"), "concat", &[random])?
    } else {
        id
    };
    let bounds = js.get_static(&options, "supportedBoundaries")?;
    let bounds = if js.nullish(&bounds) {
        default_boundaries(js)?
    } else {
        leaf_effect::freeze(js, iterable::collect(js, &bounds)?)?
    };
    js.spread(
        &receiver,
        js.record_static(&[
            ("id", id),
            ("supportedBoundaries", bounds),
            ("exported", js.array(&[])?),
            ("shutdownCalls", js.number(0.0)),
        ])?,
    )?;
    let failures = Cell::new(js.numeric(&js.get_static(&options, "failExports")?).unwrap_or_default());
    let retryable = defaults(js, &options, "retryable", true)?;
    let reject_ack = defaults(js, &options, "rejectAck", false)?;
    let data = js.record_static(&[
        ("receiver", receiver),
        ("retryable", retryable),
        ("rejectAck", reject_ack),
    ])?;
    callback::bind_callback(js, &data, move |[data, operation, args]| {
        if js.text(&operation).as_deref() == Some("shutdown") {
            return shutdown(js, &js.get_static(&data, "receiver")?);
        }
        test_export(js, &data, &failures, &args)
    })
}

fn test_export<J: Js>(js: J, data: &J::Value, failures: &Cell<f64>, args: &J::Value) -> JsResult<J> {
    let [batch, signal] = [js.get_static(args, "0")?, js.get_static(args, "1")?];
    let promise = js.global_value("Promise")?;
    if js.truthy(&js.get_static(&signal, "aborted")?) {
        let reason = js.get_static(&signal, "reason")?;
        let error = if js.nullish(&reason) {
            js.new_instance("Error", &[js.string("export aborted")])?
        } else {
            reason
        };
        return js.call_static(&promise, "reject", &[error]);
    }

    let receiver = js.get_static(data, "receiver")?;
    let published = js.get_static(&receiver, "exported")?;
    js.call_static(&published, "push", std::slice::from_ref(&batch))?;
    let count = if failures.get() == f64::INFINITY {
        f64::MAX
    } else {
        failures.get()
    };
    let remaining = policy(js, "testExporter", &json!(count))?;
    if let Some(remaining) = js.numeric(&remaining) {
        if failures.get() != f64::INFINITY {
            failures.set(remaining);
        }
        let error = js.new_instance("Error", &[js.string("test exporter failure")])?;
        return js.call_static(&promise, "reject", &[error]);
    }
    ack(
        js,
        &batch,
        js.get_static(data, "retryable")?,
        js.get_static(data, "rejectAck")?,
    )
}

fn shutdown<J: Js>(js: J, receiver: &J::Value) -> JsResult<J> {
    let calls = js
        .numeric(&js.get_static(receiver, "shutdownCalls")?)
        .unwrap_or(f64::NAN);
    js.set_static(receiver, "shutdownCalls", &js.number(calls + 1.0))?;
    js.call_static(&js.global_value("Promise")?, "resolve", &[])
}

fn default_boundaries<J: Js>(js: J) -> JsResult<J> {
    leaf_effect::freeze(js, js.array(&[js.string("none")])?)
}

fn defaults<J: Js>(js: J, source: &J::Value, key: &'static str, default: bool) -> JsResult<J> {
    let value = js.get_static(source, key)?;
    Ok(if js.nullish(&value) { js.boolean(default) } else { value })
}

fn ack<J: Js>(js: J, batch: &J::Value, retryable: J::Value, reject: J::Value) -> JsResult<J> {
    let input = json!({
        "batchId": leaf_effect::encode(js, js.get_static(batch, "batchId")?)?,
        "retryable": leaf_effect::encode(js, retryable)?,
        "reject": leaf_effect::encode(js, reject)?,
    });
    let ack = leaf_effect::freeze(js, policy(js, "exportAck", &input)?)?;
    js.call_static(&js.global_value("Promise")?, "resolve", &[ack])
}

fn policy<J: Js>(js: J, operation: &str, input: &Value) -> JsResult<J> {
    let value = leaf_effect::observation(js, operation, input, |_, _| Ok(Value::Null))?;
    leaf_effect::decode(js, &value)
}
