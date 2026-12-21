//! IndexedDB write transactions: the Rust task runs against one readwrite transaction whose
//! store effects the caller supplies; failures abort it and map to browser observation errors.

use super::super::{
    Js, JsResult,
    callback::bind_callback,
    promise::{Scope, promise},
};
use super::{database_error, request_value, transaction_done};

const FAILURES: [(&str, &str, &str); 4] = [
    (
        "identity",
        "unavailable",
        "duplicate browser observation identity has different data",
    ),
    (
        "batch",
        "unavailable",
        "duplicate browser observation batchId has different events",
    ),
    (
        "missing",
        "unavailable",
        "critical browser observation event was not durably staged",
    ),
    (
        "quota",
        "quota",
        "browser observation capacity contains only protected critical events",
    ),
];

/// `[database, stores, operation, input, message, effects]` → the task result once committed.
pub(super) fn write<J: Js>(js: J, hooks: J::Value, input: &J::Value) -> JsResult<J> {
    let at = |index: &'static str| js.get_static(input, index);
    let transaction = js.call(&at("0")?, "transaction", &[at("1")?, js.string("readwrite")])?;
    let done = transaction_done(js, transaction.clone())?;
    let values = [at("2")?, at("3")?, at("4")?, at("5")?];
    promise(js, move |scope| async move {
        let [operation, task_input, message, effects] = values;
        match run(
            js,
            &scope,
            (&hooks, &transaction, &done),
            [operation, task_input, effects],
        )
        .await
        {
            Ok(result) => Ok(result),
            Err(error) => {
                let error = js.caught(error)?;
                if let Err(abort) = js.call(&transaction, "abort", &[]) {
                    js.caught(abort)?;
                }
                let _ = scope.wait_result(Ok(done)).await.map_err(|failure| js.caught(failure));
                Err(js.throw(database_error(js, &hooks, error, message)?))
            }
        }
    })
}

async fn run<J: Js>(
    js: J,
    scope: &Scope<J>,
    (hooks, transaction, done): (&J::Value, &J::Value, &J::Value),
    [operation, input, effects]: [J::Value; 3],
) -> JsResult<J> {
    let pairs = js.invoke(&effects, &js.undefined(), std::slice::from_ref(transaction))?;
    let callbacks = js.new_instance("Map", &[pairs])?;
    let reject = bind_callback(js, hooks, move |[hooks, raw, _]| {
        let key = js.text(&raw).unwrap_or_default();
        let Some((_, code, detail)) = FAILURES.iter().find(|(name, _, _)| *name == key) else {
            return Err(js.error("TypeError", "unknown browser observation failure"));
        };
        let codes = js.get(&hooks, "BROWSER_OBSERVATION_ERROR_CODES")?;
        let error = js.construct(
            &js.get(&hooks, "BrowserObservationError")?,
            &[js.get(&codes, code)?, js.string(detail)],
        )?;
        Err(js.throw(error))
    })?;
    js.call(&callbacks, "set", &[js.string("reject"), reject])?;
    let runtime = js.call(hooks, "requireRuntime", &[])?;
    let result = scope
        .wait_result(js.call(&runtime, "task", &[operation, input, callbacks]))
        .await?;
    scope.wait_result(Ok(done.clone())).await?;
    Ok(result)
}

/// The events and batches stores with readers for one batch and one event id.
pub(super) fn batch_effects<J: Js>(js: J, transaction: &J::Value) -> JsResult<J> {
    let events = js.call(transaction, "objectStore", &[js.string("events")])?;
    let batches = js.call(transaction, "objectStore", &[js.string("batches")])?;
    let read_batch = bind_callback(js, &batches, move |[batches, id, _]| {
        request_value(js, js.call(&batches, "get", &[id])?)
    })?;
    let read_event = bind_callback(js, &events, move |[events, id, _]| {
        let index = js.call(&events, "index", &[js.string("eventId")])?;
        request_value(js, js.call(&index, "get", &[id])?)
    })?;
    js.record(&[
        ("events", events),
        ("batches", batches),
        ("readBatch", read_batch),
        ("readEvent", read_event),
    ])
}

/// The acknowledgment task's effects over the events, batches and meta stores.
pub(super) fn acknowledgment_effects<J: Js>(js: J, transaction: &J::Value) -> JsResult<J> {
    let effects = batch_effects(js, transaction)?;
    let meta = js.call(transaction, "objectStore", &[js.string("meta")])?;
    js.set(&effects, "meta", &meta)?;
    let read_usage = bind_callback(js, &meta, move |[meta, _, _]| {
        request_value(js, js.call(&meta, "get", &[js.string("usage")])?)
    })?;
    let read_event = bind_callback(js, &effects, move |[effects, id, _]| {
        let pending = js.call(&effects, "readEvent", &[id])?;
        promise(js, move |scope| async move {
            let event = scope.wait_result(Ok(pending)).await?;
            if js.is_undefined(&event) {
                return Ok(js.null());
            }
            let pick = |key: &'static str| -> JsResult<J, (&'static str, J::Value)> { Ok((key, js.get(&event, key)?)) };
            js.record(&[pick("batchId")?, pick("runId")?, pick("sequence")?, pick("bytes")?])
        })
    })?;
    let delete_event = bind_callback(js, &effects, move |[effects, key, _]| {
        js.call(&js.get(&effects, "events")?, "delete", &[key])?;
        Ok(js.undefined())
    })?;
    let commit = bind_callback(js, &effects, move |[effects, input, _]| {
        js.call(&js.get(&effects, "batches")?, "delete", &[js.get(&input, "batchId")?])?;
        js.call(&js.get(&effects, "meta")?, "put", &[js.get(&input, "usage")?])?;
        Ok(js.undefined())
    })?;
    let pairs = [
        ("readBatch", js.get(&effects, "readBatch")?),
        ("readUsage", read_usage),
        ("readEvent", read_event),
        ("deleteEvent", delete_event),
        ("commitAck", commit),
    ];
    let mut entries = Vec::new();
    for (name, callback) in pairs {
        entries.push(js.array(&[js.string(name), callback])?);
    }
    js.array(&entries)
}
