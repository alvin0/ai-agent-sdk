use super::{Js, JsResult, overlay, policy};
use crate::js_glue::callback::bind_callback;

pub(super) fn attach<J: Js>(
    js: J,
    state: &J::Value,
    hooks: J::Value,
    (programs, catalog): (J::Value, J::Value),
) -> JsResult<J, ()> {
    let work = bind_callback(js, state, move |[state, _, _]| Ok(js.number(work_steps(js, &state)?)))?;
    let position = bind_callback(js, state, move |[state, _, _]| {
        js.record(&[
            ("workStep", js.number(work_steps(js, &state)? + 1.0)),
            (
                "finalizing",
                js.boolean(!js.is_undefined(&js.get(&state, "finalizeUntil")?)),
            ),
        ])
    })?;
    let stop_hooks = hooks.clone();
    let stop = bind_callback(js, state, move |[state, pending, _]| {
        admission(js, &state, &stop_hooks, pending)
    })?;
    let context = js.object()?;
    attach_sections(js, (state, &context), &hooks, &programs)?;
    for key in [
        "options",
        "signal",
        "emit",
        "emitMaintenance",
        "root",
        "turn",
        "modelCallReports",
    ] {
        js.set(&context, key, &js.get(state, key)?)?;
    }
    attach_accessors(js, state, &context)?;
    js.set(&context, "position", &position)?;
    js.set(&context, "admissionStop", &stop)?;
    for (key, value) in [
        ("workSteps", work),
        ("position", position),
        ("admissionStop", stop),
        ("finalContext", context),
        ("programCatalog", catalog),
    ] {
        js.set(state, key, &value)?;
    }
    Ok(())
}

fn attach_sections<J: Js>(
    js: J,
    (state, context): (&J::Value, &J::Value),
    hooks: &J::Value,
    programs: &J::Value,
) -> JsResult<J, ()> {
    let options = js.get(state, "options")?;
    let signal = js.get(state, "signal")?;
    let section_args = js.opt_call(programs, "keys", &[])?;
    let args = if js.nullish(&section_args) {
        js.array(&[])?
    } else {
        section_args
    };
    let mapper = js.get(hooks, "programSectionId")?;
    let ids = js.call(&js.global_value("Array")?, "from", &[args, mapper])?;
    let ids = js.new_instance("Set", &[ids])?;
    let sections = js.get(&options, "contextSections")?;
    if !js.nullish(&sections) {
        let test = bind_callback(js, &ids, move |[ids, section, _]| {
            js.call(&ids, "has", &[js.get(&section, "id")?])
        })?;
        let sections = js.call(&sections, "filter", &[test])?;
        if js.truthy(&js.get(&sections, "length")?) {
            let options = overlay(js, options, &[("contextSections", sections)])?;
            let runtime = js.call(hooks, "createTurnContextSections", &[options, signal])?;
            let data = js.record(&[("state", state.clone()), ("runtime", runtime)])?;
            let reconcile = bind_callback(js, &data, move |[data, step, _]| {
                let state = js.get(&data, "state")?;
                js.call(
                    &js.get(&data, "runtime")?,
                    "reconcile",
                    &[step, js.get(&state, "contextTouches")?, js.get(&state, "signal")?],
                )
            })?;
            js.set(context, "reconcileProgramContext", &reconcile)?;
        }
    }
    Ok(())
}

fn attach_accessors<J: Js>(js: J, state: &J::Value, context: &J::Value) -> JsResult<J, ()> {
    let object = js.global_value("Object")?;
    for key in [
        "steps",
        "retriedRounds",
        "text",
        "consecutiveFailures",
        "grantedRetries",
    ] {
        let get = bind_callback(js, state, move |[state, _, _]| js.get(&state, key))?;
        let set = bind_callback(js, state, move |[state, value, _]| {
            js.set(&state, key, &value)?;
            Ok(js.undefined())
        })?;
        let descriptor = js.record(&[
            ("get", get),
            ("set", set),
            ("enumerable", js.boolean(true)),
            ("configurable", js.boolean(true)),
        ])?;
        js.call(
            &object,
            "defineProperty",
            &[context.clone(), js.string(key), descriptor],
        )?;
    }
    Ok(())
}

fn work_steps<J: Js>(js: J, state: &J::Value) -> JsResult<J, f64> {
    Ok(js.numeric(&js.get(state, "steps")?).unwrap_or(f64::NAN)
        - js.numeric(&js.get(state, "retriedRounds")?).unwrap_or(f64::NAN))
}

fn admission<J: Js>(js: J, state: &J::Value, hooks: &J::Value, pending: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(&js.get(state, "signal")?, "aborted")?) {
        return js.record(&[("kind", js.string("aborted"))]);
    }
    let mandatory = js.call(
        hooks,
        "accountingUsageStop",
        &[js.get(&js.get(state, "options")?, "accounting")?],
    )?;
    if !js.is_undefined(&mandatory) {
        return Ok(mandatory);
    }
    let stop = js.get(state, "usageStop")?;
    if !js.is_undefined(&stop) {
        return js.get(state, "usageStop");
    }
    let reports = js.get(state, "modelCallReports")?;
    let tokens = if js.is_undefined(&pending) {
        js.call(hooks, "turnBudgetTokens", &[reports])?
    } else {
        let reports = js.call(&js.global_value("Array")?, "from", &[reports])?;
        js.call(&reports, "push", &[pending])?;
        let usage = js.call(hooks, "summarizeModelCallUsage", &[reports])?;
        js.call(hooks, "budgetTokenTotal", &[usage])?
    };
    if policy::token_budget_exhausted(js.numeric(&tokens), js.numeric(&js.get(state, "maxTotalTokens")?)) {
        js.record(&[
            ("kind", js.string("budget-exhausted")),
            ("budget", js.string("tokens")),
            ("forcedFinalAnswer", js.boolean(false)),
        ])
    } else {
        Ok(js.undefined())
    }
}
