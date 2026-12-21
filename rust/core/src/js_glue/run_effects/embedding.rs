//! Embedding receipts use opaque JS capabilities for vectors and cache entries.
//! The scheduler gets only indexes, counts and measured costs.
pub(in crate::js_glue) mod lease;
pub(in crate::js_glue) mod observation;
mod operation;
mod planner;
mod vectors;
use super::{Js, JsResult, Type};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let input = at("2")?;
    match js.text(&at("1")?).as_deref() {
        Some("captureEvent") => observation::capture(js, args),
        Some("planner") => planner::open(js, input),
        Some("measureItem") => planner::measure(js, &input, at("3")?, at("4")?),
        Some("captureVectors") => vectors::capture(js, &input),
        Some("projectVectors") => vectors::project(js, input, at("3")?, at("4")?),
        Some("defaults") => defaults(js, args, input),
        Some("execute") => operation::execute(js, args),

        Some("error") => error(js, &input),
        Some("result") => result(js, &input),
        Some("usage") => {
            let batches = at("3")?;
            let usage = js
                .elements(&input)?
                .into_iter()
                .map(|index| js.get_static(&batch_at(js, &batches, index)?, "usage"))
                .collect::<JsResult<J, Vec<_>>>()?;
            super::super::embedding_facade::dispatch(js, &js.array(&[js.string("usageBatch"), js.array(&usage)?])?)
        }
        Some("measurement") => {
            // Only the custom estimator path enters here. The scheduler
            // consumes packed UTF-8 lengths for the built-in estimator.
            let parts = js.elements(&js.get_static(&input, "contentParts")?)?;
            let texts = parts
                .iter()
                .map(|part| js.get_static(part, "text"))
                .collect::<Result<Vec<_>, _>>()?;
            let text = js.call_static(&js.array(&texts)?, "join", &[js.string("")])?;
            let mut tokens = js.invoke(&at("3")?, &js.undefined(), std::slice::from_ref(&text))?;
            let bytes = js.get_static(&js.call_static(&at("4")?, "encode", &[text])?, "byteLength")?;
            if !js.numeric(&tokens).is_some_and(f64::is_finite) {
                tokens = js.invoke(&js.global_value("String")?, &js.undefined(), &[tokens])?;
            }
            js.record_static(&[("tokens", tokens), ("bytes", bytes)])
        }
        // Failed observation is secondary to the operation rejection.
        Some("failed" | "batchFailed") => {
            let result = if js.equal(&at("1")?, &js.string("failed")) {
                end(js, &input, true)
            } else {
                (|| {
                    let error = at("3")?;
                    let status = failure_status(js, &at("4")?, &error)?;
                    js.call_static(&input, "end", &[status, error])
                })()
            };
            if let Err(error) = result {
                js.caught(error)?;
            }
            Ok(js.undefined())
        }
        key => settle(js, args, key),
    }
}

fn limits<J: Js>(js: J, input: &J::Value, default: J::Value) -> JsResult<J> {
    let mut fields = Vec::new();
    for k in ["maxItems", "maxTokens", "maxBytes"] {
        let v = js.get_static(input, k)?;
        fields.push((k, if js.type_of(&v) == Type::Number { v } else { js.null() }));
    }
    if js.equal(&js.get_static(input, "estimateTokens")?, &default) {
        fields.extend([
            ("defaultEstimator", js.boolean(true)),
            ("defaultMeasurementBytes", js.boolean(true)),
        ]);
    }
    js.record_static(&fields)
}

fn batch<J: Js>(js: J, input: &J::Value, ended: &mut bool) -> JsResult<J> {
    let get = |k| js.get_static(input, k);
    let outcome = get("outcome")?;
    let read = |k| js.get_static(&outcome, k);
    let attempts = read("attempts")?;
    js.call_static(&get("attempts")?, "push", std::slice::from_ref(&attempts))?;
    let state = read("state")?;
    match js.text(&js.get_static(&state, "phase")?).as_deref() {
        Some("failed") => return Err(js.throw(js.get_static(&state, "error")?)),
        Some("succeeded") => {}
        _ => return Err(js.error("Error", "Embedding batch did not settle")),
    }
    let vectors = js.get_static(&state, "vectors")?;
    js.call_static(
        input,
        "validateBatchResult",
        &[get("input")?, js.record_static(&[("vectors", vectors.clone())])?],
    )?;
    let captured = vectors::capture(js, &vectors)?;
    let truncated = super::super::core_surface::usage::truncated_indexes(
        js,
        &js.get_static(&captured, "indexes")?,
        &js.get_static(&captured, "flags")?,
    )?;
    let mut warnings = read("warnings")?;
    if js.truthy(&js.get_static(&truncated, "length")?) {
        let more = js.call_static(input, "truncationWarnings", &[get("truncation")?, truncated])?;
        warnings = js.call_static(&warnings, "concat", &[more])?;
    }
    let indexes = read("itemIndexes")?;
    let batch = js.record_static(&[
        ("vectors", js.get_static(&captured, "values")?),
        ("indexes", indexes.clone()),
        ("usage", read("usage")?),
        ("warnings", warnings),
    ])?;
    js.call_static(&get("batches")?, "set", &[get("index")?, batch])?;
    let observation = get("observation")?;
    if js.is_undefined(&get("cache")?) {
        *ended = true;
        js.call_static(&observation, "end", &[js.string("success")])?;
    } else {
        let write = js.record_static(&[("vectors", vectors), ("observation", observation)])?;
        js.call_static(&get("writes")?, "set", &[get("index")?, write])?;
    }
    js.record_static(&[
        ("attempts", attempts),
        ("indexes", indexes),
        ("vectors", js.get_static(&captured, "indexes")?),
    ])
}

fn error<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(input, k);
    let fault = get("fault")?;
    let read = |k| js.get_static(&fault, k);
    let code = read("code")?;
    if js.is_undefined(&code) {
        return js.new_instance("Error", &[read("message")?]);
    }
    let mut fields = vec![("provider", get("provider")?), ("model", get("model")?)];
    let indexes = read("itemIndexes")?;
    if !js.is_undefined(&indexes) {
        fields.push(("itemIndexes", indexes));
    }
    let space = get("spaceId")?;
    if js.equal(&read("embeddingFault")?, &js.string("aborted")) && !js.is_undefined(&space) {
        fields.push(("space", space));
    }
    js.construct(
        &get("EmbeddingError")?,
        &[read("message")?, code, js.record_static(&fields)?],
    )
}

fn batch_at<J: Js>(js: J, batches: &J::Value, index: J::Value) -> JsResult<J> {
    let batch = js.call_static(batches, "get", &[index])?;
    if js.is_undefined(&batch) {
        return Err(js.error("Error", "Missing completed embedding batch"));
    }
    Ok(batch)
}

// The host only expands ordered ranges of retained handles. Assembly already
// checked coverage, assigned offsets and chose the order of usage warnings.
fn result<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let batches = js.get_static(input, "batches")?;
    let source = |index| batch_at(js, &batches, index);
    let outcome = js.get_static(input, "outcome")?;
    let mut warnings = Vec::new();
    for index in js.elements(&js.get_static(&outcome, "batches")?)? {
        warnings.extend(js.elements(&js.get_static(&source(index)?, "warnings")?)?);
    }
    for warning in js.elements(&js.get_static(&outcome, "usageWarnings")?)? {
        let batch = source(js.get_static(&warning, "batch")?)?;
        warnings.push(js.call_static(
            input,
            "usageWarning",
            &[js.get_static(&warning, "code")?, js.get_static(&batch, "indexes")?],
        )?);
    }
    let usage = super::super::core_surface::usage::freeze_usage(js, js.get_static(&outcome, "usage")?)?;
    let vectors = vectors::project(
        js,
        js.get_static(&outcome, "runs")?,
        batches,
        js.get_static(input, "cached")?,
    )?;
    let prepared = js.get_static(input, "prepared")?;
    js.record_static(&[
        ("vectors", vectors),
        ("space", js.get_static(&prepared, "spaceId")?),
        ("profile", js.get_static(&prepared, "profile")?),
        ("usage", usage),
        ("warnings", js.freeze_object(js.array(&warnings)?)?),
    ])
}

fn settle<J: Js>(js: J, args: &J::Value, key: Option<&str>) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let input = at("2")?;
    let get = |k| js.get_static(&input, k);
    match key {
        Some("space") => {
            let expected = get("expectedSpace")?;
            if js.nullish(&expected) {
                js.get_static(&at("3")?, "expectedSpace")
            } else {
                Ok(expected)
            }
        }
        Some("identity") => identity(js, &input),
        Some("cacheEntry") => {
            let entry = get("entry")?;
            let hit = !js.is_undefined(&entry);
            if hit {
                js.call_static(
                    &js.global_value("Reflect")?,
                    "set",
                    &[get("cached")?, get("index")?, js.get_static(&entry, "values")?],
                )?;
            } else {
                js.call_static(&get("keys")?, "set", &[get("index")?, get("key")?])?;
            }
            Ok(js.boolean(hit))
        }
        Some("write") => {
            let vector = get("vector")?;
            let key = js.call_static(&get("keys")?, "get", &[js.get_static(&vector, "index")?])?;
            let cache = get("cache")?;
            if js.is_undefined(&cache) || js.is_undefined(&key) {
                return Ok(js.undefined());
            }
            let entry = js.record_static(&[
                ("space", js.get_static(&get("prepared")?, "spaceId")?),
                ("values", js.get_static(&vector, "values")?),
            ])?;
            js.call_static(&input, "writeEmbeddingCacheEntry", &[cache, key, entry])
        }
        Some("complete") => {
            let entry = js.call_static(&input, "get", &[at("3")?])?;
            js.call_static(&input, "delete", &[at("3")?])?;
            js.call_static(&js.get_static(&entry, "observation")?, "end", &[js.string("success")])
        }
        Some("completed") => end(js, &input, false),
        _ => Err(js.error("TypeError", "Unknown embedding receipt")),
    }
}

fn end<J: Js>(js: J, input: &J::Value, failed: bool) -> JsResult<J> {
    let get = |k| js.get_static(input, k);
    let receipt = if failed {
        let mut fields = vec![
            (
                "status",
                failure_status(js, &get("normalizeModelFailure")?, &get("error")?)?,
            ),
            ("error", get("error")?),
            ("cacheHits", get("cacheHits")?),
            (
                "providerAttempts",
                js.invoke(&get("spend")?, &js.undefined(), &[js.string("spent"), get("attempts")?])?,
            ),
        ];
        let space = get("spaceId")?;
        if !js.is_undefined(&space) {
            fields.push(("spaceId", space));
        }
        js.record_static(&fields)?
    } else {
        let result = get("result")?;
        js.record_static(&[
            ("status", js.string("success")),
            ("spaceId", js.get_static(&result, "space")?),
            ("cacheHits", get("cacheHits")?),
            (
                "providerAttempts",
                js.get_static(&js.get_static(&result, "usage")?, "providerAttempts")?,
            ),
        ])?
    };
    js.call_static(&get("observer")?, "end", &[receipt])
}

fn identity<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(input, k);

    let identity = get("identity")?;
    if js.is_undefined(&identity) {
        return Ok(js.undefined());
    }
    let test = super::super::callback::bind_callback(js, input, move |[host, kind, _]| {
        let profile = js.get_static(&js.get_static(&host, "prepared")?, "profile")?;
        let actual = js.get_static(&profile, "compatibilityIdentity")?;
        if js.equal(&kind, &js.string("matches")) {
            Ok(js.boolean(js.equal(&actual, &js.get_static(&host, "identity")?)))
        } else {
            js.invoke(&js.global_value("String")?, &js.undefined(), &[actual])
        }
    })?;
    let facts = js.record_static(&[("identity", identity), ("route", get("provider")?)])?;
    js.call_static(
        input,
        "compositionPolicy",
        &[
            js.string("embeddingPreparedIdentity"),
            facts,
            test,
            get("embeddingFault")?,
        ],
    )
}

fn failure_status<J: Js>(js: J, normalize: &J::Value, error: &J::Value) -> JsResult<J> {
    let normalized = js.invoke(normalize, &js.undefined(), std::slice::from_ref(error))?;
    let code = js.text(&js.get_static(&normalized, "code")?);
    Ok(js.string(crate::composition::embedding_observation::terminal_status(
        code.as_deref(),
    )))
}

fn defaults<J: Js>(js: J, args: &J::Value, input: J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let limits = js.get_static(&input, "batchLimits")?;
    if !matches!(js.type_of(&limits), Type::Undefined | Type::Object) {
        let message = js.string("`batchLimits` must be an object when it is provided");
        return Err(js.throw(js.invoke(&at("4")?, &js.undefined(), &[message])?));
    }
    let fault = at("5")?;
    let identifier = |key| {
        super::super::composition::dispatch(
            js,
            "compositionEmbeddingInput",
            &js.array(&[
                js.string("identifier"),
                js.get_static(&input, key)?,
                fault.clone(),
                js.string(key),
            ])?,
        )
    };
    let provider = identifier("provider")?;
    let model = identifier("model")?;
    let truncation = js.get_static(&input, "truncation")?;
    let concurrency = js.invoke(&at("3")?, &js.undefined(), &[js.get_static(&input, "concurrency")?])?;
    let cache = js.invoke(&at("6")?, &js.undefined(), &[js.get_static(&input, "cache")?])?;
    let identity = super::super::composition::dispatch(
        js,
        "compositionEmbeddingInput",
        &js.array(&[js.string("fallback"), input, fault])?,
    )?;
    js.record_static(&[
        ("provider", provider),
        ("model", model),
        ("cache", cache),
        ("identity", identity),
        (
            "truncation",
            if js.nullish(&truncation) {
                js.string("reject")
            } else {
                truncation
            },
        ),
        (
            "concurrency",
            js.number(js.numeric(&concurrency).unwrap_or(0.).min(f64::from(u32::MAX))),
        ),
    ])
}
