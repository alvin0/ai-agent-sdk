//! The scheduler call for one round's tool calls.

use super::{Js, JsResult, argument, optional, or, string};
use crate::js_glue::{callback::callback_with, promise::promise};

struct Round<J: Js> {
    state: J::Value,
    plan: J::Value,
    round: J::Value,
    step: J::Value,
    hooks: J::Value,
}

/// `scheduleToolCalls` with the turn's bounds, plan and program grants.
pub(super) fn tools<J: Js>(js: J, [state, plan, round, step]: [J::Value; 4], hooks: J::Value) -> JsResult<J> {
    let input = Round {
        state,
        plan,
        round,
        step,
        hooks,
    };
    promise(js, move |scope| async move {
        let options = schedule_options(js, &input)?;
        let internal = internal_options(js, &input)?;
        scope
            .wait_result(js.call(&input.hooks, "scheduleToolCalls", &[options, internal]))
            .await
    })
}

/// Copy only the defined values, in order.
fn present<J: Js>(js: J, target: &J::Value, fields: &[(&str, J::Value)]) -> JsResult<J, ()> {
    for (key, value) in fields {
        if !js.is_undefined(value) {
            js.set(target, key, value)?;
        }
    }
    Ok(())
}

fn schedule_options<J: Js>(js: J, input: &Round<J>) -> JsResult<J> {
    let state = &input.state;
    let options = js.get(state, "options")?;
    let tools = js.get(&options, "tools")?;
    if js.is_undefined(&tools) {
        return Err(js.error("Error", "tool dispatch requires a tool catalog"));
    }
    let bounds = js.get(state, "bounds")?;
    let target = js.record(&[
        ("calls", js.get(&input.round, "calls")?),
        ("catalog", tools),
        ("history", js.get(&options, "history")?),
        ("signal", js.get(state, "signal")?),
        ("parentTrace", js.get(state, "root")?),
        ("emit", js.get(state, "emit")?),
        ("position", position(js, input, &options)?),
    ])?;
    copy_bounds(js, &target, &bounds, input)?;
    let accounting = js.get(&options, "accounting")?;
    present(
        js,
        &target,
        &[
            ("accounting", accounting),
            ("recover", js.get(&input.plan, "recover")?),
            ("toolErrorRendering", js.get(&options, "toolErrorRendering")?),
            ("spillStore", js.get(&options, "spillStore")?),
            ("logger", js.get(&options, "logger")?),
            ("interceptors", js.get(&options, "interceptors")?),
            ("approvals", js.get(&options, "approvals")?),
            ("maxDurationMs", finite(js, js.get(&bounds, "maxToolDurationMs")?)),
        ],
    )?;
    checkpoint(js, &target, input, options)?;
    Ok(target)
}

fn position<J: Js>(js: J, input: &Round<J>, options: &J::Value) -> JsResult<J> {
    let position = js.record(&[("turn", js.get(&input.state, "turn")?), ("step", input.step.clone())])?;
    let fields = [
        ("runId", optional(js, &js.get(options, "accounting")?, "runId")?),
        (
            "conversationId",
            optional(js, &js.get(options, "trace")?, "conversationId")?,
        ),
    ];
    present(js, &position, &fields)?;
    Ok(position)
}

fn copy_bounds<J: Js>(js: J, target: &J::Value, bounds: &J::Value, input: &Round<J>) -> JsResult<J, ()> {
    let infinity = || js.number(f64::INFINITY);
    js.set(target, "maxParallel", &js.get(bounds, "maxParallel")?)?;
    let limit = or(js, js.get(&input.plan, "dispatchLimit")?, infinity());
    js.set(target, "dispatchLimit", &limit)?;
    js.set(target, "declineReason", &js.get(&input.plan, "declineReason")?)?;
    for (key, field) in [
        ("maxResultBytes", "maxToolResultBytes"),
        ("maxResultTokens", "maxToolResultTokens"),
        ("resultOverflow", "toolResultOverflow"),
        ("teardownTimeoutMs", "toolTeardownTimeoutMs"),
    ] {
        js.set(target, key, &js.get(bounds, field)?)?;
    }
    Ok(())
}

/// `Number.isFinite(value) ? value : undefined`.
fn finite<J: Js>(js: J, value: J::Value) -> J::Value {
    let finite = js.type_of(&value) == crate::js_glue::Type::Number && js.numeric(&value).is_some_and(f64::is_finite);
    if finite { value } else { js.undefined() }
}

fn checkpoint<J: Js>(js: J, target: &J::Value, input: &Round<J>, options: J::Value) -> JsResult<J, ()> {
    let hooks = js.get(&options, "hooks")?;
    if js.is_undefined(&optional(js, &hooks, "checkpoint")?) {
        return Ok(());
    }
    let data = js.record(&[
        ("hooks", hooks),
        ("options", options),
        ("signal", js.get(&input.state, "signal")?),
        ("runtime", input.hooks.clone()),
    ])?;
    let checkpoint = callback_with(js, &data, |js, data, args| {
        let hooks = js.get(&data, "hooks")?;
        let checkpoint = js.get(&hooks, "checkpoint")?;
        let value = if js.nullish(&checkpoint) {
            js.undefined()
        } else {
            js.invoke(&checkpoint, &hooks, &[argument(js, args, 0)])?
        };
        let pending = js.call(&js.global_value("Promise")?, "resolve", &[value])?;
        let name = js.record(&[("name", js.string("checkpoint"))])?;
        let input = [pending, js.get(&data, "options")?, js.get(&data, "signal")?, name];
        js.call(&js.get(&data, "runtime")?, "runHook", &input)
    })?;
    js.set(target, "checkpoint", &checkpoint)
}

fn internal_options<J: Js>(js: J, input: &Round<J>) -> JsResult<J> {
    let (state, plan) = (&input.state, &input.plan);
    let admission = if js.truthy(&js.get(plan, "unboundedAdmission")?) {
        js.string("unbounded")
    } else {
        or(js, js.get(plan, "admissionLimit")?, js.number(f64::INFINITY))
    };
    let target = js.record(&[
        ("onToolActivity", js.get(state, "toolActivity")?),
        ("admissionLimit", admission),
    ])?;
    if js.truthy(&js.get(plan, "restrictFinalization")?) {
        let restrict = callback_with(js, state, |js, state, args| {
            let name = js.get(&argument(js, args, 0), "toolName")?;
            if js.truthy(&js.call(&js.get(&state, "finalizeTools")?, "has", &[name])?) {
                return Ok(js.undefined());
            }
            Ok(or(js, js.get(&state, "finalizeReason")?, js.string("steps")))
        })?;
        js.define(&target, "restrict", &restrict)?;
    }
    if js.truthy(&js.get(plan, "declineRepeated")?) {
        let decline = callback_with(js, plan, |js, plan, args| {
            let id = string(js, js.get(&argument(js, args, 0), "callId")?)?;
            let repeated = js.call(&js.get(&plan, "individuallyRepeatedCallIds")?, "has", &[id])?;
            Ok(if js.truthy(&repeated) {
                js.string("repeated-tool-call")
            } else {
                js.undefined()
            })
        })?;
        js.define(&target, "decline", &decline)?;
    }
    let fields = ["programCatalog", "programs", "programResults"].map(|key| (key, js.get(state, key)));
    let fields = fields
        .into_iter()
        .map(|(key, value)| value.map(|value| (key, value)))
        .collect::<Result<Vec<_>, _>>()?;
    present(js, &target, &fields)?;
    Ok(target)
}
