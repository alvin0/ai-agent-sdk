//! `glue('nodeObservation', [action, inputs], hooks)`: observability-node's journal helpers —
//! failures, frames and checksums, option capture, runtime batches and segment recovery.

use super::{Js, JsResult, Type, callback::bind_callback};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let action = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let inputs = js.get(&args, "1")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "journalFailure" => journal_failure(
            js,
            &hooks,
            (&js.text(&at("0")?).unwrap_or_default(), at("1")?),
            at("2")?,
        ),
        "checksum" => runtime_policy(js, &hooks, ("journal.checksum", at("0")?), &[]),
        "validEvent" => {
            let facts = js.record(&[("event", at("0")?), ("eventId", at("1")?)])?;
            runtime_policy(
                js,
                &hooks,
                ("journal.event", facts),
                &[js.function(move |[_, value, _]| iso_date(js, &value))?],
            )
        }
        "isoDate" => iso_date(js, &at("1")?),
        "captureItem" => capture_item(js, &hooks, &at("0")?),
        "parseLine" => {
            let facts = js.record(&[("line", at("0")?), ("segment", at("1")?), ("lineNumber", at("2")?)])?;
            let effect = js.function(move |[effect, value, _]| parse_effect(js, &effect, value))?;
            runtime_policy(js, &hooks, ("journal.runtimeRead", facts), &[effect])
        }
        "optionEffects" => option_effects(js, &hooks, at("0")?, at("1")?),
        "runtimeOptions" => {
            let result = option_effects(js, &hooks, js.string("journal.runtimeOptions"), at("0")?)?;
            freeze(js, js.get(&result, "supportedBoundaries")?)?;
            freeze(js, result)
        }
        "limits" => option_effects(js, &hooks, js.string("journal.limits"), at("0")?),
        "runtimeBatch" => runtime_batch(js, &hooks, &at("0")?),
        "appendLine"
        | "diskEffects"
        | "journalFault"
        | "filesystemTask"
        | "wireLogger"
        | "requestLogger"
        | "combineLoggers"
        | "runtimeExporter"
        | "recoverRuntimeObservation" => super::node_observation_effects::dispatch(js, &action, &inputs, hooks),
        _ => super::node_observation_recovery::dispatch(js, &action, &inputs, hooks),
    }
}

pub(super) fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

/// `requireRuntime().policy(operation, input, ...callbacks)`.
pub(super) fn runtime_policy<J: Js>(
    js: J,
    hooks: &J::Value,
    (operation, input): (&str, J::Value),
    rest: &[J::Value],
) -> JsResult<J> {
    let runtime = js.call(hooks, "requireRuntime", &[])?;
    let mut args = vec![js.string(operation), input];
    args.extend_from_slice(rest);
    js.call(&runtime, "policy", &args)
}

/// A `NodeObservationError` for a corrupt or failed journal.
pub(super) fn journal_failure<J: Js>(
    js: J,
    hooks: &J::Value,
    (code, message): (&str, J::Value),
    cause: J::Value,
) -> JsResult<J> {
    let codes = js.get(hooks, "NODE_OBSERVATION_ERROR_CODES")?;
    let mut args = vec![js.get(&codes, code)?, message];
    if !js.is_undefined(&cause) {
        args.push(js.record(&[("cause", cause)])?);
    }
    js.construct(&js.get(hooks, "NodeObservationError")?, &args)
}

pub(super) fn iso_date<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if js.type_of(value) != Type::String {
        return Ok(js.boolean(false));
    }
    let date = js.global_value("Date")?;
    let parsed = js.call(&date, "parse", std::slice::from_ref(value))?;
    if !js.numeric(&parsed).is_some_and(f64::is_finite) {
        return Ok(js.boolean(false));
    }
    let iso = js.call(
        &js.new_instance("Date", std::slice::from_ref(value))?,
        "toISOString",
        &[],
    )?;
    Ok(js.boolean(js.equal(&iso, value)))
}

fn parse_json<J: Js>(js: J, text: J::Value) -> JsResult<J> {
    js.call(&js.global_value("JSON")?, "parse", &[text])
}

fn parse_effect<J: Js>(js: J, effect: &J::Value, value: J::Value) -> JsResult<J> {
    if js.text(effect).as_deref() == Some("parse") {
        parse_json(js, value)
    } else {
        iso_date(js, &value)
    }
}

fn capture_item<J: Js>(js: J, hooks: &J::Value, item: &J::Value) -> JsResult<J> {
    let payload = js.call(&js.global_value("JSON")?, "stringify", std::slice::from_ref(item))?;
    let effect = bind_callback(js, &payload, move |[payload, effect, value]| {
        if js.text(&effect).as_deref() == Some("parse") {
            parse_json(js, payload)
        } else {
            iso_date(js, &value)
        }
    })?;
    let rehydrate = bind_callback(js, hooks, move |[hooks, kind, message]| {
        if js.text(&kind).as_deref() != Some("JournalCorrupt") {
            return Ok(js.undefined());
        }
        journal_failure(js, &hooks, ("corrupt", message), js.undefined())
    })?;
    runtime_policy(js, hooks, ("journal.runtimeCapture", payload), &[effect, rehydrate])
}

/// Answers the option plan's effects from the caller's options, capturing `now` and `segmentId`.
fn option_effects<J: Js>(js: J, hooks: &J::Value, operation: J::Value, options: J::Value) -> JsResult<J> {
    let state = js.record(&[("options", options)])?;
    let effects = bind_callback(js, &state, move |[state, effect, name]| {
        option_effect(js, &state, &effect, name)
    })?;
    let operation = js.text(&operation).unwrap_or_default();
    let plan = runtime_policy(js, hooks, (&operation, js.null()), &[effects])?;
    let result = js.object()?;
    js.spread(&result, plan)?;
    let now = js.get(&state, "now")?;
    let now = if js.nullish(&now) {
        js.function(move |_| js.new_instance("Date", &[]))?
    } else {
        now
    };
    js.set(&result, "now", &now)?;
    let segment = js.get(&state, "segmentId")?;
    let segment = if js.nullish(&segment) {
        bind_callback(js, hooks, move |[hooks, _, _]| {
            let bytes = js.invoke(&js.get(&hooks, "randomBytes")?, &js.undefined(), &[js.number(12.0)])?;
            js.call(&bytes, "toString", &[js.string("hex")])
        })?
    } else {
        segment
    };
    js.set(&result, "segmentId", &segment)?;
    Ok(result)
}

fn option_effect<J: Js>(js: J, state: &J::Value, effect: &J::Value, name: J::Value) -> JsResult<J> {
    let options = js.get(state, "options")?;
    let key = js.text(&name).unwrap_or_default();
    match js.text(effect).unwrap_or_default().as_str() {
        "isOptions" => Ok(js.boolean(js.type_of(&options) == Type::Object && !js.nullish(&options))),
        "field" => {
            let value = js.get(&options, &key)?;
            Ok(if key != "rootDir" || js.type_of(&value) == Type::String {
                value
            } else {
                js.null()
            })
        }
        "limit" => {
            let value = js.get(&options, &key)?;
            if js.nullish(&value) {
                return Ok(js.null());
            }
            let finite = js.type_of(&value) == Type::Number && js.numeric(&value).is_some_and(f64::is_finite);
            Ok(if finite { value } else { js.boolean(false) })
        }
        "validCallback" => {
            let value = js.get(&options, &key)?;
            Ok(js.boolean(js.is_undefined(&value) || js.type_of(&value) == Type::Function))
        }
        "captureCallback" => {
            let slot = if key == "now" { "now" } else { "segmentId" };
            js.set(state, slot, &js.get(&options, slot)?)?;
            Ok(js.null())
        }
        other => Err(js.error("Error", &format!("Unknown journal option effect: {other}"))),
    }
}

fn runtime_batch<J: Js>(js: J, hooks: &J::Value, batch: &J::Value) -> JsResult<J> {
    let batch_id = js.get(batch, "id")?;
    let mut items = Vec::new();
    for list in ["events", "runRecords"] {
        for item in js.elements(&js.call(&js.global_value("Array")?, "from", &[js.get(batch, list)?])?)? {
            items.push(capture_item(js, hooks, &item)?);
        }
    }
    let items = js.array(&items)?;
    let facts = js.record(&[("batchId", batch_id.clone()), ("items", items.clone())])?;
    let receipt = runtime_policy(js, hooks, ("journal.runtimeBatch", facts), &[])?;
    let result = js.object()?;
    js.spread(&result, receipt.clone())?;
    js.set(&result, "batchId", &batch_id)?;
    js.set(&result, "items", &items)?;
    let acknowledgment = js.invoke(
        &js.get(hooks, "deepFreeze")?,
        &js.undefined(),
        &[js.get(&receipt, "acknowledgment")?],
    )?;
    js.set(&result, "acknowledgment", &acknowledgment)?;
    js.set(&result, "keys", &freeze(js, js.get(&receipt, "keys")?)?)?;
    Ok(result)
}
