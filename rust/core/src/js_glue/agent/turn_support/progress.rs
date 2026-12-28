//! Tool progress bookkeeping.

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
