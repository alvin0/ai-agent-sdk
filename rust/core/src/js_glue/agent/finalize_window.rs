use super::{Js, JsResult};
use crate::execution::finalization::{finalize_window_fits, finalize_window_reason};

pub(super) fn open<J: Js>(js: J, ctx: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let reason = js.get(ctx, "reason")?;
    let kind = js.opt_get(&reason, "kind")?;
    let number = |key| js.get(ctx, key).map(|value| js.numeric(&value).unwrap_or(f64::NAN));
    let budget = js.equal(&kind, &js.string("budget-exhausted"));
    let eligible = if budget {
        finalize_window_reason(2, js.truthy(&js.get(&reason, "forcedFinalAnswer")?), 0.0, 0.0)
    } else {
        js.equal(&kind, &js.string("completed"))
            && finalize_window_reason(1, false, number("workStep")?, number("maxSteps")?)
    };
    if !eligible || !can_open(js, ctx, hooks)? {
        return Ok(js.undefined());
    }
    let options = js.get(ctx, "options")?;
    let finalize = js.get(&options, "finalize")?;
    if js.nullish(&finalize) {
        return Ok(js.undefined());
    }
    let input = js.record(&[("text", js.get(ctx, "text")?), ("reason", reason.clone())])?;
    let prompt = js.call(&finalize, "prompt", &[input])?;
    if js.is_undefined(&prompt) {
        return Ok(prompt);
    }
    let event = js.record(&[("kind", js.string("user")), ("message", prompt)])?;
    let row = js.call(&js.get(&options, "history")?, "append", &[event])?;
    let seq = js.get(&row, "seq")?;
    let budget = if budget {
        js.get(&reason, "budget")?
    } else {
        js.string("steps")
    };
    let messages = js.call(&js.get(&options, "history")?, "messages", &[])?;
    let assistant = js.function(move |[message, _, _]| {
        Ok(js.boolean(js.equal(&js.get(&message, "role")?, &js.string("assistant"))))
    })?;
    let message = js.call(&messages, "findLast", &[assistant])?;
    js.record(&[
        ("origin", reason),
        ("budget", budget),
        ("message", message),
        ("until", js.number(number("workStep")? + number("finalizeSteps")?)),
        ("promptSeq", seq),
    ])
}

fn can_open<J: Js>(js: J, ctx: &J::Value, hooks: &J::Value) -> JsResult<J, bool> {
    if !js.is_undefined(&js.get(ctx, "finalizeUntil")?)
        || js.is_undefined(&js.get(&js.get(ctx, "options")?, "finalize")?)
        || !js.numeric(&js.get(ctx, "finalizeSteps")?).is_some_and(|n| n > 0.0)
        || !js.truthy(&js.call(&js.get(ctx, "text")?, "trim", &[])?)
        || js.truthy(&js.get(&js.get(ctx, "signal")?, "aborted")?)
        || !js.is_undefined(&js.call(ctx, "admissionStop", &[])?)
        || js.truthy(&js.call(hooks, "hasQueuedInput", &[js.get(&js.get(ctx, "options")?, "history")?])?)
    {
        return Ok(false);
    }
    let spent = js.call(hooks, "turnBudgetTokens", &[js.get(ctx, "modelCallReports")?])?;
    if js.is_undefined(&spent) {
        return Ok(true);
    }
    let reserve = js.call(hooks, "costliestRequest", &[js.get(ctx, "modelCallReports")?])?;
    let maximum = js.get(ctx, "maxTotalTokens")?;
    let number = |value| js.numeric(value).unwrap_or(f64::NAN);
    Ok(finalize_window_fits(number(&spent), number(&reserve), number(&maximum)))
}
