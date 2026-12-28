mod open;
mod plugin;
mod transaction;

use super::{Js, JsResult, Type, callback::callback_with, promise::Deferred};
use crate::observability::companion;
use serde_json::Value;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.get(&args, "0")?;
    let input = js.get(&args, "1")?;
    let arg = |index| js.get(&input, index);
    match js.text(&operation).as_deref() {
        Some("positiveSafeInteger") => {
            let value = arg("0")?;
            let value = if js.type_of(&value) == Type::Number {
                value
            } else {
                js.null()
            };
            let input = js.record(&[("value", value), ("field", arg("1")?)])?;
            policy(js, "storage.positive", input_json(js, input)?)
        }
        Some("safeDatabaseName") => policy(js, "browser.databaseName", input_json(js, arg("0")?)?),
        Some("requestValue") => request_value(js, arg("0")?),
        Some("transactionDone") => transaction_done(js, arg("0")?),
        Some("raceAbort") => race_abort(js, arg("0")?, arg("1")?),
        Some("mapDatabaseError") => database_error(js, &hooks, arg("0")?, arg("1")?),
        Some("openDatabase") => open::open(js, hooks, [arg("0")?, arg("1")?, arg("2")?]),
        Some("defaultUsage") => js.record(&[
            ("key", js.string("usage")),
            ("eventCount", js.number(0.0)),
            ("totalBytes", js.number(0.0)),
            ("nextOrder", js.number(1.0)),
        ]),
        Some("serializedBytes") => {
            let encoder = js.new_instance("TextEncoder", &[])?;
            let encoded = js.call(&encoder, "encode", &[arg("0")?])?;
            js.get(&encoded, "byteLength")
        }
        Some("itemIdentity") => item_identity(js, arg("0")?),
        Some("requiredFactory") => required_factory(js, &arg("0")?),
        Some("writeTransaction") => transaction::write(js, hooks, &input),
        Some("batchEffects") => transaction::batch_effects(js, &arg("0")?),
        Some("acknowledgmentEffects") => transaction::acknowledgment_effects(js, &arg("0")?),
        Some("runtimePlugin") => plugin::plugin(js, hooks, &arg("0")?),
        _ => Err(js.error("TypeError", "Unknown IndexedDB support operation")),
    }
}

pub(super) fn policy<J: Js>(js: J, operation: &str, input: Value) -> JsResult<J> {
    match companion::dispatch(operation, &input, &mut |_, _| Ok(Value::Null)) {
        Ok(result) => output_json(js, result),
        Err(fault) => {
            let kind = fault.kind();
            let message = output_json(js, Value::String(fault.message))?;
            Err(js.throw(js.new_instance(kind, &[message])?))
        }
    }
}

fn output_json<J: Js>(js: J, value: Value) -> JsResult<J> {
    js.parse(js.string(&crate::js_json_utf16::decode_with(value.to_string(), true)))
}

fn input_json<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    let raw = js.text(&js.stringify(value)?).unwrap_or_default();
    serde_json::from_str(&crate::js_json_utf16::encode(&raw))
        .map_err(|error| js.error("SyntaxError", &error.to_string()))
}

fn item_identity<J: Js>(js: J, item: J::Value) -> JsResult<J> {
    let fields = if js.has(&item, "eventId")? {
        let event_id = js.get(&item, "eventId")?;
        let correlation = js.get(&item, "correlation")?;
        js.record(&[
            ("eventId", event_id),
            ("correlation", js.record(&[("runId", js.get(&correlation, "runId")?)])?),
            ("sequence", js.get(&item, "sequence")?),
            ("priority", js.get(&item, "priority")?),
        ])?
    } else {
        js.record(&[("runId", js.get(&item, "runId")?)])?
    };
    policy(js, "browser.identity", input_json(js, fields)?)
}

fn required_factory<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let factory = js.get(options, "indexedDB")?;
    let factory = if js.nullish(&factory) {
        js.global_value("indexedDB")?
    } else {
        factory
    };
    if js.is_undefined(&factory) || js.type_of(&js.get(&factory, "open")?) != Type::Function {
        return Err(js.error("TypeError", "IndexedDB observation exporter requires indexedDB"));
    }
    Ok(factory)
}

fn browser_error<J: Js>(js: J, hooks: &J::Value, code: &str, message: J::Value) -> JsResult<J> {
    js.construct(&js.get(hooks, "BrowserObservationError")?, &[js.string(code), message])
}

fn database_error<J: Js>(js: J, hooks: &J::Value, error: J::Value, message: J::Value) -> JsResult<J> {
    if js.type_of(&error) == Type::Object && js.equal(&js.get(&error, "name")?, &js.string("QuotaExceededError")) {
        return browser_error(
            js,
            hooks,
            "OBSERVABILITY_BROWSER_QUOTA",
            js.string("browser observation quota exceeded"),
        );
    }
    if js.is_instance(&error, &js.get(hooks, "BrowserObservationError")?)? {
        return Ok(error);
    }
    browser_error(js, hooks, "OBSERVABILITY_EXPORT_FAILED", message)
}

fn error_from<J: Js>(js: J, source: &J::Value, fallback: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    let error = js.get(source, "error")?;
    if js.nullish(&error) { fallback() } else { Ok(error) }
}

fn request_value<J: Js>(js: J, request: J::Value) -> JsResult<J> {
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let success = callback_with(js, &js.array(&[request.clone(), resolve])?, |js, pair, _| {
        let borrowed = js.get(&pair, "0")?;
        let resolve = js.get(&pair, "1")?;
        clear_handlers(js, &borrowed, &["onsuccess", "onerror"])?;
        js.invoke(&resolve, &js.undefined(), &[js.get(&borrowed, "result")?])
    })?;
    let reject_error = reject.clone();
    let failure = callback_with(js, &js.array(&[request.clone(), reject])?, |js, pair, _| {
        let borrowed = js.get(&pair, "0")?;
        let reject = js.get(&pair, "1")?;
        clear_handlers(js, &borrowed, &["onsuccess", "onerror"])?;
        let error = error_from(js, &borrowed, || {
            js.new_instance("Error", &[js.string("IndexedDB request failed")])
        })?;
        js.invoke(&reject, &js.undefined(), &[error])
    })?;
    let setup = js
        .set(&request, "onsuccess", &success)
        .and_then(|()| js.set(&request, "onerror", &failure));
    reject_setup(js, &reject_error, setup)?;
    Ok(promise)
}

fn transaction_done<J: Js>(js: J, transaction: J::Value) -> JsResult<J> {
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let complete = callback_with(js, &js.array(&[transaction.clone(), resolve])?, |js, pair, _| {
        let handle = js.get(&pair, "0")?;
        let resolve = js.get(&pair, "1")?;
        clear_handlers(js, &handle, &["oncomplete", "onabort", "onerror"])?;
        js.invoke(&resolve, &js.undefined(), &[])
    })?;
    let reject_error = reject.clone();
    let abort = callback_with(js, &js.array(&[transaction.clone(), reject])?, |js, pair, _| {
        let handle = js.get(&pair, "0")?;
        let reject = js.get(&pair, "1")?;
        clear_handlers(js, &handle, &["oncomplete", "onabort", "onerror"])?;
        let error = error_from(js, &handle, || {
            js.new_instance(
                "DOMException",
                &[js.string("IndexedDB transaction aborted"), js.string("AbortError")],
            )
        })?;
        js.invoke(&reject, &js.undefined(), &[error])
    })?;
    let setup = (|| {
        js.set(&transaction, "oncomplete", &complete)?;
        js.set(&transaction, "onabort", &abort)?;
        js.set(&transaction, "onerror", &js.function(move |_| Ok(js.undefined()))?)
    })();
    reject_setup(js, &reject_error, setup)?;
    Ok(promise)
}

fn reject_setup<J: Js>(js: J, reject: &J::Value, setup: JsResult<J, ()>) -> JsResult<J, ()> {
    if let Err(error) = setup {
        js.invoke(reject, &js.undefined(), &[js.caught(error)?])?;
    }
    Ok(())
}

fn clear_handlers<J: Js>(js: J, target: &J::Value, handlers: &[&str]) -> JsResult<J, ()> {
    for handler in handlers {
        js.set(target, handler, &js.null())?;
    }
    Ok(())
}

fn abort_reason<J: Js>(js: J, signal: &J::Value) -> JsResult<J> {
    let reason = js.get(signal, "reason")?;
    if js.nullish(&reason) {
        js.new_instance(
            "DOMException",
            &[js.string("browser observation aborted"), js.string("AbortError")],
        )
    } else {
        Ok(reason)
    }
}

fn race_abort<J: Js>(js: J, pending: J::Value, signal: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(&signal, "aborted")?) {
        return js.call(&js.global_value("Promise")?, "reject", &[abort_reason(js, &signal)?]);
    }
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let watched = signal.clone();
    let stop = reject.clone();
    let abort = js.function(move |_| js.invoke(&stop, &js.undefined(), &[abort_reason(js, &watched)?]))?;
    let reject_error = reject.clone();
    let handler = |callback| {
        let signal = signal.clone();
        let abort = abort.clone();
        js.function(move |[value, _, _]| {
            js.unlisten(&signal, &abort)?;
            js.invoke(&callback, &js.undefined(), &[value])
        })
    };
    let setup = (|| {
        js.listen(&signal, &abort)?;
        js.call(&pending, "then", &[handler(resolve)?, handler(reject)?])?;
        Ok(())
    })();
    reject_setup(js, &reject_error, setup)?;
    Ok(promise)
}
