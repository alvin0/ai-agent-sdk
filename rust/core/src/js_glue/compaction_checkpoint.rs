use super::{Js, JsResult, Type, iterable, model_metadata};
use crate::memory::compactor::{PRESSURE_BACKOFF_STEPS, checkpoint_bound};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.get_static(args, "0")?;
    let value = js.get_static(args, "1")?;
    match js.text(&method).as_deref() {
        Some("append") => append(js, value, js.get_static(args, "2")?, js.get_static(args, "3")?),
        Some("errorCode") => error_code(js, &value),
        Some("errorMessage") => {
            if js.is_instance(&value, &js.global_value("Error")?)? {
                js.get_static(&value, "message")
            } else {
                js.global_call("String", &[value])
            }
        }
        _ => Err(js.error("TypeError", "Unknown compaction checkpoint operation")),
    }
}

fn append<J: Js>(js: J, history: J::Value, checkpoint: J::Value, input: J::Value) -> JsResult<J> {
    let id = js.get_static(&input, "compactionId")?;
    let summary = js.get_static(&input, "summarized")?;
    let seqs = js.get_static(&input, "shadowedSeqs")?;
    let before = js.get_static(&input, "totalBefore")?;
    let after = js.get_static(&input, "estimatedTokensAfter")?;
    let threshold = js.get_static(&input, "thresholdTokens")?;
    let non_compactable = js.get_static(&input, "estimatedNonCompactableTokens")?;
    let backoff = js.get_static(&input, "pressureBackoff")?;
    let commit = js.get_static(&history, "appendBatch")?;
    let summary = summary_event(js, &summary, &id, [seqs.clone(), before, after])?;
    let replacement = js.record(&[("kind", js.string("user")), ("message", checkpoint)])?;
    let replacement = js.record(&[("event", replacement), ("surfaceOp", replacement_range(js, seqs)?)])?;
    let end = end_event(js, id, [threshold, non_compactable, backoff])?;
    let batch = js.array(&[
        js.record(&[("event", summary)])?,
        replacement,
        js.record(&[("event", end)])?,
    ])?;
    js.invoke(&commit, &history, &[batch])?;
    Ok(js.undefined())
}

fn summary_event<J: Js>(js: J, summary: &J::Value, id: &J::Value, [seqs, before, after]: [J::Value; 3]) -> JsResult<J> {
    let event = js.record(&[
        ("kind", js.string("compaction-summary")),
        ("compactionId", id.clone()),
        ("summary", js.get_static(summary, "summary")?),
        ("shadowedSeqs", seqs),
        ("estimatedTokensBefore", before),
        ("estimatedTokensAfter", after),
        ("provider", js.get_static(summary, "provider")?),
        ("model", js.get_static(summary, "model")?),
    ])?;
    if !js.is_undefined(&js.get_static(summary, "usage")?) {
        js.define(&event, "usage", &js.get_static(summary, "usage")?)?;
    }
    Ok(event)
}

fn replacement_range<J: Js>(js: J, seqs: J::Value) -> JsResult<J> {
    let observe = || {
        let mut values = Vec::new();
        iterable::for_each(js, &seqs, |seq| {
            values.push(seq);
            Ok(())
        })?;
        values
            .into_iter()
            .map(|seq| model_metadata::number(js, seq))
            .collect::<JsResult<J, Vec<_>>>()
    };
    let from = checkpoint_bound(observe()?, true);
    let to = checkpoint_bound(observe()?, false);
    js.record(&[
        ("op", js.string("replace")),
        ("from", js.number(from)),
        ("to", js.number(to)),
        ("targets", seqs),
    ])
}

fn end_event<J: Js>(js: J, id: J::Value, [threshold, non_compactable, backoff]: [J::Value; 3]) -> JsResult<J> {
    let at = js.call_static(&js.new_instance("Date", &[])?, "toISOString", &[])?;
    let end = js.record(&[
        ("kind", js.string("compaction-end")),
        ("compactionId", id),
        ("status", js.string("completed")),
        ("at", at),
    ])?;
    if !js.is_undefined(&threshold) {
        js.define(&end, "thresholdTokens", &threshold)?;
    }
    js.define(&end, "estimatedNonCompactableTokens", &non_compactable)?;
    if !js.is_undefined(&backoff) {
        js.define(&end, "backoffReason", &backoff)?;
        js.define(&end, "cooldownSteps", &js.number(f64::from(PRESSURE_BACKOFF_STEPS)))?;
    }
    Ok(end)
}

fn error_code<J: Js>(js: J, error: &J::Value) -> JsResult<J> {
    if js.type_of(error) == Type::Object && js.has(error, "code")? {
        let code = js.get_static(error, "code")?;
        if js.type_of(&code) == Type::String {
            return js.get_static(error, "code");
        }
    }
    Ok(js.undefined())
}
