//! The runtime capability preflight: identities for every plugin first, then method capture, and
//! embedding identity plans whose sources are claimed exactly once.

use super::super::{Js, JsResult, callback::bind_callback};
use super::{freeze, hook, policy};

const STEPS: [(&str, &str, &str); 5] = [
    ("providerIdentities", "providerPlan", "preflightRuntimeProviders"),
    ("exporterIdentities", "exporterPlan", "preflightExporterIdentities"),
    ("generationMethods", "providers", "captureProviderMethods"),
    ("embeddingMethods", "embedding", "captureEmbeddingMethods"),
    ("exporterMethods", "exporters", "captureExporterMethods"),
];

/// Runs `capabilityPreflight`, which orders the identity and capture steps.
pub(super) fn capabilities<J: Js>(
    js: J,
    hooks: &J::Value,
    [providers, exporters, fallback, signal]: [J::Value; 4],
) -> JsResult<J> {
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("input", providers),
        ("exporterInput", exporters),
        ("fallback", fallback),
        ("signal", signal),
    ])?;
    let effect = bind_callback(js, &state, move |[state, kind, _]| {
        step(js, &state, &js.text(&kind).unwrap_or_default())
    })?;
    policy(js, hooks, ("capabilityPreflight", js.null()), (effect, None))?;
    let plan = js.get(&state, "providerPlan")?;
    freeze(
        js,
        js.record(&[
            ("selection", js.get(&plan, "generation")?),
            ("providers", js.get(&state, "providers")?),
            ("embeddingProviders", js.get(&state, "embedding")?),
            ("exporters", js.get(&state, "exporters")?),
        ])?,
    )
}

fn step<J: Js>(js: J, state: &J::Value, kind: &str) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let signal = js.get(state, "signal")?;
    if kind == "abort" {
        return hook(js, &hooks, "checkPreflightAbort", &[signal]);
    }
    let (_, target, function) = STEPS
        .iter()
        .find(|(name, _, _)| *name == kind)
        .ok_or_else(|| js.error("TypeError", "effects[kind] is not a function"))?;
    let input = match kind {
        "providerIdentities" => vec![js.get(state, "input")?, js.get(state, "fallback")?, signal],
        "exporterIdentities" => vec![js.get(state, "exporterInput")?, signal],
        "generationMethods" => vec![js.get(&js.get(state, "providerPlan")?, "generation")?, signal],
        "embeddingMethods" => vec![js.get(&js.get(state, "providerPlan")?, "embedding")?, signal],
        _ => vec![js.get(state, "exporterPlan")?, signal],
    };
    js.set(state, target, &hook(js, &hooks, function, &input)?)?;
    Ok(js.undefined())
}

/// Generation selection plus an embedding identity plan from one provider scan.
pub(super) fn providers<J: Js>(js: J, hooks: &J::Value, [input, fallback, signal]: [J::Value; 3]) -> JsResult<J> {
    let scan = hook(js, hooks, "scanProviders", &[input, fallback, js.boolean(true), signal])?;
    let generation = js.get(&scan, "generation")?;
    let embedding = js.elements(&js.call(&js.global_value("Array")?, "from", &[js.get(&scan, "embedding")?])?)?;
    let at = |index: usize| embedding.get(index).cloned().unwrap_or_else(|| js.undefined());
    let plan = identity_plan(js, hooks, at(0), at(1))?;
    freeze(js, js.record(&[("generation", generation), ("embedding", plan)])?)
}

fn frozen_copy<J: Js>(js: J, items: J::Value) -> JsResult<J> {
    freeze(js, js.call(&js.global_value("Array")?, "from", &[items])?)
}

/// A frozen plan whose sources stay private to the one capture that claims them.
pub(super) fn identity_plan<J: Js>(js: J, hooks: &J::Value, providers: J::Value, sources: J::Value) -> JsResult<J> {
    let plan = freeze(js, js.record(&[("providers", frozen_copy(js, providers)?)])?)?;
    let sources = frozen_copy(js, sources)?;
    js.call(&js.get(hooks, "sourcesByPlan")?, "set", &[plan.clone(), sources])?;
    Ok(plan)
}

/// Captures each embedding provider's `setup`; a repeated capture returns the first result.
pub(super) fn embedding_methods<J: Js>(js: J, hooks: &J::Value, plan: J::Value, signal: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("plan", plan.clone()),
        ("signal", signal.clone()),
        ("result", js.array(&[])?),
    ])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        method_step(js, &state, &js.text(&kind).unwrap_or_default(), payload)
    })?;
    if let Err(error) = policy(js, hooks, ("embeddingMethods", js.null()), (effect, None)) {
        js.caught(error)?;
        hook(js, hooks, "checkPreflightAbort", &[signal])?;
        return Err(js.throw(hook(js, hooks, "invalidPreflight", &[])?));
    }
    let methods = js.get(hooks, "methodsByPlan")?;
    let mut captured = js.call(&methods, "get", std::slice::from_ref(&plan))?;
    if js.nullish(&captured) {
        captured = freeze(js, js.get(&state, "result")?)?;
    }
    js.call(&methods, "set", &[plan, captured.clone()])?;
    Ok(captured)
}

fn method_step<J: Js>(js: J, state: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let plan = js.get(state, "plan")?;
    match kind {
        "abort" => hook(js, &hooks, "checkPreflightAbort", &[js.get(state, "signal")?]),
        "claim" => {
            if js.truthy(&js.call(&js.get(&hooks, "methodsByPlan")?, "has", std::slice::from_ref(&plan))?) {
                return Ok(js.null());
            }
            let by_plan = js.get(&hooks, "sourcesByPlan")?;
            let sources = js.call(&by_plan, "get", std::slice::from_ref(&plan))?;
            js.set(state, "sources", &sources)?;
            js.call(&by_plan, "delete", std::slice::from_ref(&plan))?;
            if js.is_undefined(&sources) {
                Ok(js.boolean(false))
            } else {
                js.get(&js.get(&plan, "providers")?, "length")
            }
        }
        _ => {
            let index = js.text(&js.global_call("String", &[payload])?).unwrap_or_default();
            let provider = js.get(&js.get(&plan, "providers")?, &index)?;
            let source = js.get(&js.get(state, "sources")?, &index)?;
            let setup = hook(js, &hooks, "capturedMethod", &[source, js.string("setup")])?;
            let entry = js.object()?;
            js.spread(&entry, provider)?;
            js.set(&entry, "setup", &setup)?;
            js.call(&js.get(state, "result")?, "push", &[freeze(js, entry)?])?;
            Ok(js.null())
        }
    }
}
