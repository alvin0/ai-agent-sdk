//! `indexedDbObservationExporter`: the inert runtime plugin over IndexedDB; the database opens
//! only in explicit readiness and each delivery batch is staged as one exported item list.

use super::super::{Js, JsResult, Type, callback::bind_callback, promise::promise};
use super::race_abort;

const OPTION_KEYS: [&str; 6] = [
    "id",
    "databaseName",
    "indexedDB",
    "maxEvents",
    "maxBytes",
    "openTimeoutMs",
];

pub(super) fn plugin<J: Js>(js: J, hooks: J::Value, value: &J::Value) -> JsResult<J> {
    if !js.is_undefined(value) && js.type_of(value) != Type::Object {
        return Err(js.error("TypeError", "IndexedDB observation exporter options must be an object"));
    }
    let options = capture(js, value)?;
    let id = js.get(&options, "id")?;
    let id = if js.nullish(&id) { js.string("indexeddb") } else { id };
    js.call(&hooks, "requireRuntime", &[])?;
    let state = js.record(&[("hooks", hooks.clone()), ("options", options)])?;
    let ready = bind_callback(js, &state, move |[state, signal, _]| ready(js, state, signal))?;
    let stage = bind_callback(js, &state, move |[state, item, _]| {
        js.call(&required(js, &state)?, "stageRuntime", &[item])
    })?;
    let export = bind_callback(js, &state, move |[state, batch, signal]| {
        export(js, &required(js, &state)?, batch, signal)
    })?;
    let shutdown = bind_callback(js, &state, move |[state, signal, _]| {
        promise(js, move |scope| async move {
            let exporter = js.get(&state, "exporter")?;
            if !js.is_undefined(&exporter) {
                scope.wait_result(js.call(&exporter, "shutdown", &[signal])).await?;
            }
            Ok(js.undefined())
        })
    })?;
    let definition = js.record(&[
        ("id", id),
        ("supportedBoundaries", js.array(&[js.string("local-durable")])?),
        ("ready", ready),
        ("stage", stage),
        ("export", export),
        ("shutdown", shutdown),
    ])?;
    js.invoke(
        &js.get(&hooks, "defineObservationExporter")?,
        &js.undefined(),
        &[definition],
    )
}

/// The defined options, frozen.
fn capture<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let options = js.object()?;
    if !js.is_undefined(value) {
        for key in OPTION_KEYS {
            let field = js.get(value, key)?;
            if !js.is_undefined(&field) {
                js.set(&options, key, &field)?;
            }
        }
    }
    js.call(&js.global_value("Object")?, "freeze", &[options])
}

/// Opens the exporter once; readiness is shared and each caller races it against its signal.
fn ready<J: Js>(js: J, state: J::Value, signal: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        js.call(&signal, "throwIfAborted", &[])?;
        if js.is_undefined(&js.get(&state, "exporter")?) {
            let class = js.get(&js.get(&state, "hooks")?, "RuntimeIndexedDbExporter")?;
            js.set(
                &state,
                "exporter",
                &js.construct(&class, &[js.get(&state, "options")?])?,
            )?;
        }
        if js.is_undefined(&js.get(&state, "readiness")?) {
            js.set(
                &state,
                "readiness",
                &js.call(&js.get(&state, "exporter")?, "ready", &[])?,
            )?;
        }
        scope
            .wait_result(race_abort(js, js.get(&state, "readiness")?, signal))
            .await?;
        Ok(js.undefined())
    })
}

fn required<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let exporter = js.get(state, "exporter")?;
    if js.is_undefined(&exporter) {
        return Err(js.error("Error", "IndexedDB runtime observation exporter is not ready"));
    }
    Ok(exporter)
}

fn first<J: Js>(js: J, list: &J::Value, key: &str) -> JsResult<J> {
    js.opt_get(&js.get(list, "0")?, key)
}

/// Stages the batch's events and run records as one item list, acknowledging them all.
fn export<J: Js>(js: J, exporter: &J::Value, batch: J::Value, signal: J::Value) -> JsResult<J> {
    let exporter = exporter.clone();
    promise(js, move |scope| async move {
        let (events, records) = (js.get(&batch, "events")?, js.get(&batch, "runRecords")?);
        let mut items = js.elements(&events)?;
        items.extend(js.elements(&records)?);
        let mut created = first(js, &events, "occurredAt")?;
        if js.nullish(&created) {
            created = first(js, &records, "endedAt")?;
        }
        if js.nullish(&created) {
            created = js.call(&js.new_instance("Date", &[])?, "toISOString", &[])?;
        }
        let id = js.get(&batch, "id")?;
        let args = [id.clone(), created, js.array(&items)?, signal];
        scope.wait_result(js.call(&exporter, "exportRuntime", &args)).await?;
        let pluck = |list: &J::Value, key: &str| -> JsResult<J> {
            let values = js
                .elements(list)?
                .iter()
                .map(|item| js.get(item, key))
                .collect::<Result<Vec<_>, _>>()?;
            js.array(&values)
        };
        let ack = js.record(&[
            ("batchId", id),
            ("acceptedEventIds", pluck(&events, "eventId")?),
            ("acceptedRunIds", pluck(&records, "runId")?),
        ])?;
        js.call(&js.global_value("Object")?, "freeze", &[ack])
    })
}
