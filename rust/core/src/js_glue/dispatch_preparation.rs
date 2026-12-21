//! Dispatch preparation for one model round: the turn's repeat, cycle, token
//! and time budgets decide which tool calls may run and how the rest decline.

use super::{Js, JsResult};

/// Plan fields replaced by host values in the prepared dispatch.
const REPLACED: [&str; 5] = ["remaining", "projectedCycle", "budgetTokens", "repeatedIds", "recovery"];

pub(super) fn prepare<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let ctx = js.get_static(args, "0")?;
    let round = js.get_static(args, "1")?;
    let hooks = js.get_static(args, "2")?;
    let calls = js.get_static(&round, "calls")?;
    let mut keys = Vec::new();
    let mut ids = Vec::new();
    let string = js.global_value("String")?;
    for call in js.elements(&calls)? {
        keys.push(js.call(&hooks, "repeatKey", std::slice::from_ref(&call))?);
        ids.push(js.call(&string, "call", &[js.undefined(), js.get_static(&call, "callId")?])?);
    }
    let keys = js.array(&keys)?;
    let input = policy_input(js, (&ctx, &round), keys.clone(), js.array(&ids)?)?;
    let effect = {
        let (ctx, calls, hooks) = (ctx.clone(), calls.clone(), hooks.clone());
        js.function(move |[kind, index, _]| effect(js, (&ctx, &calls, &hooks), &kind, &index))?
    };
    let plan = js.call(
        &hooks,
        "agentPolicy",
        &[js.string("turnDispatchPrepare"), input, effect],
    )?;
    assemble(js, (&ctx, &hooks), &plan, keys)
}

fn optional<J: Js>(js: J, value: &J::Value, key: &'static str) -> JsResult<J> {
    if js.nullish(value) {
        Ok(js.undefined())
    } else {
        js.get_static(value, key)
    }
}

fn policy_input<J: Js>(js: J, (ctx, round): (&J::Value, &J::Value), keys: J::Value, ids: J::Value) -> JsResult<J> {
    let bounds = js.get_static(ctx, "bounds")?;
    let last = js.get_static(ctx, "lastRepeat")?;
    let field = |source: &J::Value, key: &'static str| js.get_static(source, key);
    let calls = field(round, "calls")?;
    js.record(&[
        ("keys", keys),
        ("callCount", field(&calls, "length")?),
        ("ids", ids),
        ("actions", field(ctx, "actionSteps")?),
        ("priorKey", optional(js, &last, "key")?),
        ("priorCount", optional(js, &last, "count")?),
        ("maxCalls", field(&bounds, "maxToolCalls")?),
        ("toolCalls", field(ctx, "toolCalls")?),
        ("repeatLimit", field(&bounds, "repeatToolLimit")?),
        ("cycleLength", field(&bounds, "maxToolCycleLength")?),
        ("cycleLimit", field(&bounds, "toolCycleLimit")?),
        ("maxTokens", field(ctx, "maxTotalTokens")?),
        (
            "finalizing",
            js.boolean(!js.is_undefined(&field(ctx, "finalizeUntil")?)),
        ),
        ("maxDuration", field(ctx, "maxTurnDurationMs")?),
        ("usageRequired", js.boolean(js.truthy(&field(round, "usageRequired")?))),
        ("finalizeReason", field(ctx, "finalizeReason")?),
        ("onExhausted", field(&bounds, "onExhausted")?),
    ])
}

/// Token spend, elapsed time, or whether the indexed call's tool is budget-exempt.
fn effect<J: Js>(
    js: J,
    (ctx, calls, hooks): (&J::Value, &J::Value, &J::Value),
    kind: &J::Value,
    index: &J::Value,
) -> JsResult<J> {
    match js.text(kind).as_deref() {
        Some("tokens") => js.call(hooks, "turnBudgetTokens", &[js.get_static(ctx, "modelCallReports")?]),
        Some("time") => js.call(ctx, "timeSpent", &[]),
        _ => {
            let tools = js.get_static(&js.get_static(ctx, "options")?, "tools")?;
            if js.nullish(&tools) {
                return Ok(js.boolean(false));
            }
            let key = js.call(&js.global_value("String")?, "call", &[js.undefined(), index.clone()])?;
            let call = js.get(calls, &js.text(&key).unwrap_or_default())?;
            let tool = js.call(&tools, "get", &[js.get_static(&call, "toolName")?])?;
            let exempt = !js.nullish(&tool) && js.equal(&js.get_static(&tool, "budgetExempt")?, &js.boolean(true));
            Ok(js.boolean(exempt))
        }
    }
}

fn or_else<J: Js>(js: J, value: J::Value, fallback: J::Value) -> J::Value {
    if js.nullish(&value) { fallback } else { value }
}

fn assemble<J: Js>(js: J, (ctx, hooks): (&J::Value, &J::Value), plan: &J::Value, keys: J::Value) -> JsResult<J> {
    let prepared = js.object()?;
    let names = js.call(&js.global_value("Object")?, "keys", std::slice::from_ref(plan))?;
    for name in js.elements(&names)? {
        let name = js.text(&name).unwrap_or_default();
        if !REPLACED.contains(&name.as_str()) {
            js.set(&prepared, &name, &js.get(plan, &name)?)?;
        }
    }
    let at = |key: &'static str| js.get_static(plan, key);
    let repeated = js.new_instance("Set", &[at("repeatedIds")?])?;
    let recovered = js.new_instance("Set", &[])?;
    js.set_static(&prepared, "keys", &keys)?;
    js.set_static(
        &prepared,
        "remaining",
        &or_else(js, at("remaining")?, js.number(f64::INFINITY)),
    )?;
    js.set_static(
        &prepared,
        "projectedCycle",
        &or_else(js, at("projectedCycle")?, js.undefined()),
    )?;
    js.set_static(
        &prepared,
        "budgetTokens",
        &or_else(js, at("budgetTokens")?, js.undefined()),
    )?;
    js.set_static(&prepared, "individuallyRepeatedCallIds", &repeated)?;
    js.set_static(&prepared, "recoveredCallIds", &recovered)?;
    let recover = if js.truthy(&at("recovery")?) {
        let input = js.record(&[
            ("successfulCalls", js.get_static(ctx, "successfulCalls")?),
            ("lastRepeat", js.get_static(ctx, "lastRepeat")?),
            ("individuallyRepeatedCallIds", repeated),
            ("recoveredCallIds", recovered),
            ("tools", js.get_static(&js.get_static(ctx, "options")?, "tools")?),
        ])?;
        js.call(hooks, "createRepeatRecovery", &[input])?
    } else {
        js.undefined()
    };
    js.set_static(&prepared, "recover", &recover)?;
    Ok(prepared)
}
