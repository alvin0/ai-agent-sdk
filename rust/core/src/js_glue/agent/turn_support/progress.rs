//! Tool progress bookkeeping and the turn's exhaustion assessment.

use super::{Js, JsResult, argument, optional, string, user_note};
use crate::js_glue::callback::callback_with;

/// Record one round's tool results through the `turnToolProgress` policy.
pub(super) fn record<J: Js>(js: J, [ctx, calls, results, keys]: [J::Value; 4], hooks: J::Value) -> JsResult<J> {
    let input = progress_input(js, &ctx, &calls, &keys)?;
    let state = js.record(&[
        ("ctx", ctx),
        ("calls", calls),
        ("results", results),
        ("keys", keys),
        ("hooks", hooks.clone()),
    ])?;
    let effect = callback_with(js, &state, |js, state, args| progress_effect(js, &state, args))?;
    js.call(&hooks, "agentPolicy", &[js.string("turnToolProgress"), input, effect])?;
    Ok(js.undefined())
}

fn progress_input<J: Js>(js: J, ctx: &J::Value, calls: &J::Value, keys: &J::Value) -> JsResult<J> {
    let mut rows = Vec::new();
    for (index, call) in js.elements(calls)?.into_iter().enumerate() {
        rows.push(js.record(&[
            ("key", js.get(keys, &index.to_string())?),
            ("id", string(js, js.get(&call, "callId")?)?),
            ("tool", js.get(&call, "toolName")?),
        ])?);
    }
    let bounds = js.get(ctx, "bounds")?;
    js.record(&[
        ("calls", js.array(&rows)?),
        ("errors", js.get(ctx, "consecutiveErrors")?),
        ("previous", js.get(ctx, "lastRepeat")?),
        ("repeated", js.get(ctx, "repeatedLimit")?),
        ("errorWarning", js.get(&bounds, "consecutiveToolErrorWarningAt")?),
        ("repeatWarning", js.get(&bounds, "repeatToolWarningAt")?),
        ("repeatLimit", js.get(&bounds, "repeatToolLimit")?),
    ])
}

fn progress_effect<J: Js>(js: J, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
    let kind = js.text(&argument(js, args, 0)).unwrap_or_default();
    let value = argument(js, args, 1);
    let ctx = js.get(state, "ctx")?;
    let field = match kind.as_str() {
        "errors" => "consecutiveErrors",
        "previous" => "lastRepeat",
        "repeated" => "repeatedLimit",
        "warn" => return warn(js, state, &ctx, &value),
        _ => return indexed(js, state, &kind, value),
    };
    js.set(&ctx, field, &value)?;
    Ok(js.undefined())
}

fn warn<J: Js>(js: J, state: &J::Value, ctx: &J::Value, value: &J::Value) -> JsResult<J> {
    let history = js.get(&js.get(ctx, "options")?, "history")?;
    let append = js.get(&history, "append")?;
    let producer = js.get(value, "producer")?;
    let text = js.get(value, "text")?;
    let note = user_note(js, &js.get(state, "hooks")?, producer, text)?;
    js.invoke(&append, &history, &[note])?;
    Ok(js.undefined())
}

fn indexed<J: Js>(js: J, state: &J::Value, kind: &str, value: J::Value) -> JsResult<J> {
    let index = js.text(&string(js, value)?).unwrap_or_default();
    let call = js.get(&js.get(state, "calls")?, &index)?;
    let result = js.get(&js.get(state, "results")?, &index)?;
    let ctx = js.get(state, "ctx")?;
    match kind {
        "failed" => optional(js, &result, "isError"),
        "eligible" => Ok(js.boolean(eligible(js, &ctx, &call, &result)?)),
        _ => {
            let row = js.record(&[
                ("callId", string(js, js.get(&call, "callId")?)?),
                ("rawArguments", js.get(&call, "rawArguments")?),
                ("definition", definition(js, &ctx, &call)?),
                ("result", result),
            ])?;
            let key = js.get(&js.get(state, "keys")?, &index)?;
            js.call(&js.get(&ctx, "successfulCalls")?, "set", &[key, row])?;
            Ok(js.undefined())
        }
    }
}

/// `ctx.options.tools?.get(call.toolName)`.
fn definition<J: Js>(js: J, ctx: &J::Value, call: &J::Value) -> JsResult<J> {
    let tools = js.get(&js.get(ctx, "options")?, "tools")?;
    if js.nullish(&tools) {
        return Ok(js.undefined());
    }
    js.call(&tools, "get", &[js.get(call, "toolName")?])
}

fn eligible<J: Js>(js: J, ctx: &J::Value, call: &J::Value, result: &J::Value) -> JsResult<J, bool> {
    if js.truthy(&js.get(result, "isError")?) {
        return Ok(false);
    }
    let declined = optional(js, &js.get(result, "meta")?, "declined")?;
    if js.equal(&declined, &js.boolean(true)) {
        return Ok(false);
    }
    let exempt = optional(js, &definition(js, ctx, call)?, "budgetExempt")?;
    Ok(!js.equal(&exempt, &js.boolean(true)))
}

const EXHAUSTION_FIELDS: [(&str, &str); 11] = [
    ("repeatedBefore", "repeatedLimitBeforeDispatch"),
    ("cycle", "cycleLimitBeforeDispatch"),
    ("tokens", "tokenLimitBeforeDispatch"),
    ("wall", "budgetIsAWall"),
    ("budgeted", "budgetedCalls"),
    ("remaining", "remaining"),
    ("errors", "consecutiveErrors"),
    ("maxSteps", "maxSteps"),
    ("repeated", "repeatedLimit"),
    ("maxTime", "maxTurnDurationMs"),
    ("maxTokens", "maxTotalTokens"),
];

/// Whether this round spent a budget, through the `turnAssessExhaustion` policy.
pub(super) fn exhaustion<J: Js>(js: J, c: J::Value, hooks: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("c", c.clone()),
        ("bounds", js.get(&c, "bounds")?),
        ("round", js.get(&c, "round")?),
        ("scheduled", js.get(&c, "scheduled")?),
        ("recovered", js.get(&c, "recoveredCallIds")?),
        ("replan", js.get(&c, "recoveredReplanKeys")?),
        ("hooks", hooks.clone()),
    ])?;
    let input = exhaustion_input(js, &state)?;
    let effect = callback_with(js, &state, |js, state, args| exhaustion_effect(js, &state, args))?;
    let label = js.string("turnAssessExhaustion");
    let result = js.call(&hooks, "agentPolicy", &[label, input, effect])?;
    let exhausted = js.get(&result, "exhausted")?;
    let exhausted = if js.nullish(&exhausted) {
        js.undefined()
    } else {
        exhausted
    };
    js.record(&[
        ("exhausted", exhausted),
        ("reportReserveReached", js.get(&result, "reportReserveReached")?),
    ])
}

fn exhaustion_input<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let [c, bounds, round, scheduled] = ["c", "bounds", "round", "scheduled"].map(|key| js.get(state, key));
    let (c, bounds, round, scheduled) = (c?, bounds?, round?, scheduled?);
    let calls = js.get(&js.get(&round, "calls")?, "length")?;
    let size = js.get(&js.get(state, "recovered")?, "size")?;
    let results = js.get(&js.get(&scheduled, "results")?, "length")?;
    let zero = |key| -> JsResult<J, bool> { Ok(js.numeric(&js.get(&scheduled, key)?) == Some(0.0)) };
    let input = js.record(&[
        ("enoughRecovered", js.boolean(js.equal(&size, &calls))),
        ("complete", js.boolean(js.equal(&results, &calls))),
        ("idle", js.boolean(zero("dispatched")?)),
        ("noDeclines", js.boolean(zero("declined")?)),
        (
            "usageRequired",
            js.boolean(js.truthy(&js.get(&round, "usageRequired")?)),
        ),
        (
            "usageUnavailable",
            js.boolean(js.truthy(&js.get(&round, "usageUnavailable")?)),
        ),
        ("aborted", js.get(&js.get(&c, "signal")?, "aborted")?),
        ("maxErrors", js.get(&bounds, "maxConsecutiveToolErrors")?),
        (
            "stop",
            js.boolean(js.text(&js.get(&bounds, "onExhausted")?).as_deref() == Some("stop")),
        ),
        (
            "finalizing",
            js.boolean(!js.is_undefined(&js.get(&c, "finalizeUntil")?)),
        ),
        ("spent", js.get(&c, "budgetTokens")?),
    ])?;
    for (key, field) in EXHAUSTION_FIELDS {
        js.define(&input, key, &js.get(&c, field)?)?;
    }
    js.define(
        &input,
        "reserveCandidate",
        &js.boolean(reserve_candidate(js, &c, &bounds)?),
    )?;
    Ok(input)
}

fn reserve_candidate<J: Js>(js: J, c: &J::Value, bounds: &J::Value) -> JsResult<J, bool> {
    let auto = js.equal(&js.get(bounds, "maxTotalTokens")?, &js.string("auto"));
    let reserve = js.numeric(&js.get(bounds, "finalReportReserveTokens")?);
    Ok(!auto && reserve.is_some_and(|tokens| tokens > 0.0) && !js.is_undefined(&js.get(c, "budgetTokens")?))
}

fn exhaustion_effect<J: Js>(js: J, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
    let c = js.get(state, "c")?;
    match js.text(&argument(js, args, 0)).as_deref() {
        Some("reserve") => {
            let bounds = js.get(state, "bounds")?;
            let input = [
                js.get(&bounds, "finalReportReserveTokens")?,
                js.get(&c, "maxTotalTokens")?,
                js.get(&c, "modelCallReports")?,
            ];
            js.call(&js.get(state, "hooks")?, "reportReserve", &input)
        }
        Some("eligible") => Ok(js.boolean(eligible_recovery(js, state)?)),
        Some("successful") => {
            let results = js.get(&js.get(state, "scheduled")?, "results")?;
            for result in js.elements(&results)? {
                if js.truthy(&js.get(&result, "isError")?) {
                    return Ok(js.boolean(false));
                }
            }
            Ok(js.boolean(true))
        }
        Some("steps") => js.call(&c, "workSteps", &[]),
        Some("time") => js.call(&c, "timeSpent", &[]),
        Some("admitted") => Ok(js.boolean(js.is_undefined(&js.call(&c, "admissionStop", &[])?))),
        Some("allRepeatedRecovered") => Ok(js.boolean(repeated_recovered(js, state, &c)?)),
        _ => {
            replan(js, state, js.truthy(&argument(js, args, 1)))?;
            Ok(js.undefined())
        }
    }
}

fn recovered<J: Js>(js: J, state: &J::Value, call: &J::Value) -> JsResult<J, bool> {
    let id = string(js, js.get(call, "callId")?)?;
    Ok(js.truthy(&js.call(&js.get(state, "recovered")?, "has", &[id])?))
}

fn eligible_recovery<J: Js>(js: J, state: &J::Value) -> JsResult<J, bool> {
    let hooks = js.get(state, "hooks")?;
    let replan = js.get(state, "replan")?;
    for call in js.elements(&js.get(&js.get(state, "round")?, "calls")?)? {
        if !recovered(js, state, &call)? {
            return Ok(false);
        }
        let key = js.call(&hooks, "repeatKey", &[call])?;
        if js.truthy(&js.call(&replan, "has", &[key])?) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn repeated_recovered<J: Js>(js: J, state: &J::Value, c: &J::Value) -> JsResult<J, bool> {
    let ids = js.get(c, "individuallyRepeatedCallIds")?;
    let ids = js.call(&js.global_value("Array")?, "from", &[ids])?;
    let recovered = js.get(state, "recovered")?;
    for id in js.elements(&ids)? {
        if !js.truthy(&js.call(&recovered, "has", &[id])?) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn replan<J: Js>(js: J, state: &J::Value, fresh: bool) -> JsResult<J, ()> {
    let hooks = js.get(state, "hooks")?;
    let keys = js.get(state, "replan")?;
    for call in js.elements(&js.get(&js.get(state, "round")?, "calls")?)? {
        if !fresh || recovered(js, state, &call)? {
            let key = js.call(&hooks, "repeatKey", &[call])?;
            js.call(&keys, "add", &[key])?;
        }
    }
    Ok(())
}
