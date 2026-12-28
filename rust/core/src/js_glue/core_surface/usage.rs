//! Embedding usage evidence: provider usage reads, warnings with their item indexes and the
//! aggregate report the Rust `embeddingUsageAggregate` policy builds from every batch.

use super::super::{Js, JsResult, Type, callback::bind_callback};
use super::{freeze, hook};

/// `Number.isSafeInteger(o[k]) && o[k] > 0 ? o[k] : 0`, re-reading the property like the expression.
fn safe_count<J: Js>(js: J, owner: &J::Value, key: &str) -> JsResult<J> {
    let number = js.global_value("Number")?;
    if !js.truthy(&js.call(&number, "isSafeInteger", &[js.get(owner, key)?])?) {
        return Ok(js.number(0.0));
    }
    if !js.numeric(&js.get(owner, key)?).is_some_and(|count| count > 0.0) {
        return Ok(js.number(0.0));
    }
    js.get(owner, key)
}

pub(super) fn read_usage<J: Js>(js: J, usage: J::Value) -> JsResult<J> {
    super::super::embedding_facade::dispatch(js, &js.array(&[js.string("usageEvidence"), usage])?)
}

pub(in crate::js_glue) fn freeze_usage<J: Js>(js: J, report: J::Value) -> JsResult<J> {
    let tokens = js.get(&report, "tokens")?;
    if !js.is_undefined(&tokens) {
        freeze(js, tokens)?;
    }
    freeze(js, report)
}

fn attach_indexes<J: Js>(js: J, warning: J::Value, indexes: &J::Value) -> JsResult<J> {
    if js.numeric(&js.get(indexes, "length")?).unwrap_or_default() == 0.0 {
        return freeze(js, warning);
    }
    let copy = js.call(&js.global_value("Array")?, "from", std::slice::from_ref(indexes))?;
    let attached = js.record(&[
        ("code", js.get(&warning, "code")?),
        ("itemIndexes", freeze(js, copy)?),
        ("message", js.get(&warning, "message")?),
    ])?;
    freeze(js, attached)
}

pub(super) fn usage_warning<J: Js>(js: J, hooks: &J::Value, code: &J::Value, indexes: &J::Value) -> JsResult<J> {
    let kind = if js.numeric(code) == Some(1.0) {
        "unreported"
    } else {
        "malformed"
    };
    let facts = js.record(&[("kind", js.string(kind))])?;
    let warning = hook(js, hooks, "compositionPolicy", &[js.string("embeddingWarning"), facts])?;
    attach_indexes(js, warning, indexes)
}

pub(super) fn truncation_warnings<J: Js>(
    js: J,
    hooks: &J::Value,
    truncation: J::Value,
    indexes: &J::Value,
) -> JsResult<J> {
    if js.numeric(&js.get(indexes, "length")?).unwrap_or_default() == 0.0 {
        return js.array(&[]);
    }
    let facts = js.record(&[("kind", js.string("truncation")), ("truncation", truncation)])?;
    let warning = hook(js, hooks, "compositionPolicy", &[js.string("embeddingWarning"), facts])?;
    if js.type_of(&warning) == Type::Null {
        return js.array(&[]);
    }
    js.array(&[attach_indexes(js, warning, indexes)?])
}

pub(super) fn aggregate<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let state = js.record(&[("input", input), ("warnings", js.array(&[])?)])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        aggregate_effect(js, &state, &kind, payload)
    })?;
    let report = hook(
        js,
        hooks,
        "compositionPolicy",
        &[js.string("embeddingUsageAggregate"), js.null(), effect],
    )?;
    let result = js.record(&[
        ("report", freeze_usage(js, report)?),
        ("warnings", freeze(js, js.get(&state, "warnings")?)?),
    ])?;
    freeze(js, result)
}

fn batch_at<J: Js>(js: J, state: &J::Value, index: &J::Value) -> JsResult<J> {
    let position = js.text(&js.call(index, "toString", &[])?).unwrap_or_default();
    js.get(&js.get(state, "batches")?, &position)
}

fn aggregate_effect<J: Js>(js: J, state: &J::Value, kind: &J::Value, payload: J::Value) -> JsResult<J> {
    let input = js.get(state, "input")?;
    match js.text(kind).as_deref() {
        Some("inputCount") => safe_count(js, &input, "inputCount"),
        Some("batches") => {
            let batches = js.get(&input, "batches")?;
            js.set(state, "batches", &batches)?;
            js.get(&batches, "length")
        }
        Some("evidence") => {
            let batch = batch_at(js, state, &payload)?;
            let attempts = safe_count(js, &batch, "attempts")?;
            let evidence = if js.is_undefined(&js.get(&batch, "usage")?) {
                js.null()
            } else {
                let read = read_usage(js, js.get(&batch, "usage")?)?;
                if js.nullish(&read) { js.object()? } else { read }
            };
            js.record(&[("attempts", attempts), ("usage", evidence)])
        }
        Some("missing") => Ok(js.boolean(js.is_undefined(&js.get(&batch_at(js, state, &payload)?, "usage")?))),
        Some("warning") => {
            let batch = batch_at(js, state, &js.get(&payload, "0")?)?;
            let warning = attach_indexes(js, js.get(&payload, "1")?, &js.get(&batch, "itemIndexes")?)?;
            js.call(&js.get(state, "warnings")?, "push", &[warning])?;
            Ok(js.null())
        }
        _ => {
            let indexes = js.call(
                &js.global_value("Array")?,
                "from",
                &[js.get(&batch_at(js, state, &payload)?, "itemIndexes")?],
            )?;
            let mut wired = Vec::new();
            for index in js.elements(&indexes)? {
                wired.push(if js.type_of(&index) != Type::Number {
                    js.null()
                } else if js.numeric(&index).is_some_and(f64::is_finite) {
                    index
                } else {
                    js.call(&js.global_value("String")?, "call", &[js.undefined(), index])?
                });
            }
            js.array(&wired)
        }
    }
}

pub(in crate::js_glue) fn truncated_indexes<J: Js>(js: J, indexes: &J::Value, flags: &J::Value) -> JsResult<J> {
    let yes = js.boolean(true);
    let mut selected = Vec::new();
    for (index, flag) in js.elements(flags)?.iter().enumerate() {
        if js.equal(flag, &yes) {
            selected.push(js.get(indexes, &index.to_string())?);
        }
    }
    js.array(&selected)
}
