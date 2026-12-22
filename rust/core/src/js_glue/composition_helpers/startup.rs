//! Transactional capability startup: providers activate, exporters become ready, and a failure
//! rolls both back against one rollback deadline. Failures surface as construction errors.

use super::super::{Js, JsResult, Type, callback::callback_with, promise::promise};
use super::hook;

const STEPS: [&str; 6] = [
    "activate",
    "ready",
    "startupAdmission",
    "beginRollback",
    "rollbackProvider",
    "rollbackExporters",
];

fn now<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    js.call(&js.get(&js.get(state, "resources")?, "platform")?, "monotonicNow", &[])
}

fn sum<J: Js>(js: J, left: &J::Value, right: &J::Value) -> J::Value {
    js.number(js.numeric(left).unwrap_or(f64::NAN) + js.numeric(right).unwrap_or(f64::NAN))
}

/// `activateRuntimeCapabilities(plan, dependencies, options)`.
pub(super) fn activate<J: Js>(js: J, hooks: &J::Value, [plan, dependencies, options]: [J::Value; 3]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let state = prepare(js, &hooks, [&plan, &dependencies, &options])?;
        let steps = js.object()?;
        for step in STEPS {
            let bound = js.record(&[("state", state.clone()), ("step", js.string(step))])?;
            let function = callback_with(js, &bound, |js, bound, args| {
                let step = js.text(&js.get(&bound, "step")?).unwrap_or_default();
                run_step(js, &js.get(&bound, "state")?, &step, args)
            })?;
            js.set(&steps, step, &function)?;
        }
        let running = hook(js, &hooks, "compositionSteps", &[js.string("runtimeStartup"), steps])?;
        if let Err(error) = scope.wait_result(Ok(running)).await {
            let error = js.caught(error)?;
            if js.type_of(&error) == Type::Object && js.has(&error, "failureCode")? {
                let class = js.get(&hooks, "AgentRuntimeConstructionError")?;
                return Err(js.throw(js.construct(&class, &[error])?));
            }
            return Err(js.throw(error));
        }
        let result = js.record(&[
            ("providers", js.get(&state, "providers")?),
            ("embeddingRegistry", js.get(&state, "embeddingRegistry")?),
            ("exporters", js.get(&state, "exporters")?),
        ])?;
        js.call(&js.global_value("Object")?, "freeze", &[result])
    })
}

fn prepare<J: Js>(js: J, hooks: &J::Value, [plan, dependencies, options]: [&J::Value; 3]) -> JsResult<J> {
    let registry = js.get(dependencies, "registry")?;
    let logger = js.get(dependencies, "logger")?;
    let resources = js.get(dependencies, "resources")?;
    let startup = hook(js, hooks, "timeoutValue", &[js.get(options, "startupTimeoutMs")?])?;
    let rollback = hook(js, hooks, "timeoutValue", &[js.get(options, "rollbackTimeoutMs")?])?;
    let signal = js.get(options, "signal")?;
    hook(js, hooks, "checkPreflightAbort", std::slice::from_ref(&signal))?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("plan", plan.clone()),
        ("resources", resources.clone()),
    ])?;
    let deadline = sum(js, &now(js, &state)?, &startup);
    let exporters = js.construct(
        &js.get(hooks, "RuntimeExporters")?,
        &[js.get(plan, "exporters")?, resources],
    )?;
    let embedding = js.construct(&js.get(hooks, "EmbeddingRegistry")?, &[])?;
    for (key, value) in [
        ("registry", registry),
        ("logger", logger),
        ("signal", signal),
        ("deadlineAt", deadline),
        ("rollbackTimeoutMs", rollback),
        ("rollbackDeadlineAt", js.undefined()),
        ("exporters", exporters),
        ("embeddingRegistry", embedding),
        ("providers", js.array(&[])?),
        ("rollback", js.undefined()),
    ] {
        js.set(&state, key, &value)?;
    }
    Ok(state)
}

/// `{ at, now }` for rollback; the deadline is fixed by its first request.
fn rollback_deadline<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    if js.nullish(&js.get(state, "rollbackDeadlineAt")?) {
        let at = sum(js, &now(js, state)?, &js.get(state, "rollbackTimeoutMs")?);
        js.set(state, "rollbackDeadlineAt", &at)?;
    }
    let clock = callback_with(js, state, |js, state, _| now(js, &state))?;
    js.record(&[("at", js.get(state, "rollbackDeadlineAt")?), ("now", clock)])
}

fn run_step<J: Js>(js: J, state: &J::Value, step: &str, args: &[J::Value]) -> JsResult<J> {
    match step {
        "activate" => attempt(js, state, activate_providers(js, state)),
        "ready" => {
            let ready = js.call(
                &js.get(state, "exporters")?,
                "ready",
                &[js.get(state, "deadlineAt")?, js.get(state, "signal")?],
            );
            attempt(js, state, ready)
        }
        "startupAdmission" => {
            let signal = js.get(state, "signal")?;
            let aborted = !js.nullish(&signal) && js.equal(&js.get(&signal, "aborted")?, &js.boolean(true));
            let at = if aborted { js.null() } else { now(js, state)? };
            js.array(&[js.boolean(aborted), at, js.get(state, "deadlineAt")?])
        }
        "beginRollback" => {
            js.set(state, "rollback", &rollback_deadline(js, state)?)?;
            js.get(&js.get(state, "providers")?, "length")
        }
        "rollbackProvider" => {
            let index = js.global_call("String", &[args.first().cloned().unwrap_or_else(|| js.undefined())])?;
            let provider = js.get(&js.get(state, "providers")?, &js.text(&index).unwrap_or_default())?;
            js.call(&provider, "close", &[js.get(state, "rollback")?])
        }
        _ => {
            let at = js.get(&js.get(state, "rollback")?, "at")?;
            js.call(&js.get(state, "exporters")?, "close", &[at])
        }
    }
}

fn activate_providers<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let plan = js.get(state, "plan")?;
    let clock = callback_with(js, state, |js, state, _| now(js, &state))?;
    let rollback = callback_with(js, state, |js, state, _| rollback_deadline(js, &state))?;
    let startup = js.record(&[("at", js.get(state, "deadlineAt")?), ("now", clock)])?;
    let input = js.record(&[
        ("registry", js.get(state, "registry")?),
        ("embeddingRegistry", js.get(state, "embeddingRegistry")?),
        ("providers", js.get(&plan, "providers")?),
        ("embeddingProviders", js.get(&plan, "embeddingProviders")?),
        ("logger", js.get(state, "logger")?),
    ])?;
    let signal = js.get(state, "signal")?;
    if !js.is_undefined(&signal) {
        js.define(&input, "signal", &signal)?;
    }
    js.define(
        &input,
        "deadlines",
        &js.record(&[("startup", startup), ("rollback", rollback)])?,
    )?;
    let providers = hook(js, &js.get(state, "hooks")?, "activateRuntimeProviders", &[input])?;
    js.set(state, "providers", &providers)?;
    Ok(js.undefined())
}

/// `attempt(action)`: `null` on success, the construction error, or a generic activation failure.
fn attempt<J: Js>(js: J, state: &J::Value, outcome: JsResult<J>) -> JsResult<J> {
    let class = js.get(&js.get(state, "hooks")?, "AgentRuntimeConstructionError")?;
    promise(js, move |scope| async move {
        match scope.wait_result(outcome).await {
            Ok(_) => Ok(js.null()),
            Err(error) => {
                let error = js.caught(error)?;
                if js.is_instance(&error, &class)? {
                    return Ok(error);
                }
                js.record(&[
                    ("failureCode", js.string("CAPABILITY_STARTUP_FAILED")),
                    ("stage", js.string("activation")),
                    ("reason", js.string("failed")),
                ])
            }
        }
    })
}
