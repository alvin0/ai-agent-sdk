use super::{Js, JsResult, overlay};
use crate::js_glue::callback::bind_callback;

pub(super) fn create<J: Js>(js: J, context: J::Value, hooks: J::Value) -> JsResult<J> {
    let state = js.record(&[("context", context), ("hooks", hooks)])?;
    bind_callback(js, &state, move |[state, call, _]| recover(js, &state, &call))
}

fn recover<J: Js>(js: J, state: &J::Value, call: &J::Value) -> JsResult<J> {
    let ctx = js.get(state, "context")?;
    let hooks = js.get(state, "hooks")?;
    let call_id = js.global_call("String", &[js.get(call, "callId")?])?;
    if !js.truthy(&js.call(&js.get(&ctx, "individuallyRepeatedCallIds")?, "has", &[call_id])?) {
        return Ok(js.undefined());
    }
    let key = js.call(&hooks, "repeatKey", std::slice::from_ref(call))?;
    let last = js.get(&ctx, "lastRepeat")?;
    if !js.equal(&js.opt_get(&last, "key")?, &key)
        || !js.equal(&js.get(&js.get(&ctx, "lastRepeat")?, "succeeded")?, &js.boolean(true))
    {
        return Ok(js.undefined());
    }
    let prior = js.call(&js.get(&ctx, "successfulCalls")?, "get", &[key])?;
    if js.is_undefined(&prior)
        || !js.equal(
            &js.get(&prior, "callId")?,
            &js.get(&js.get(&ctx, "lastRepeat")?, "callId")?,
        )
        || !js.equal(&js.get(&prior, "rawArguments")?, &js.get(call, "rawArguments")?)
        || !js.equal(&js.get(&prior, "definition")?, &definition(js, &ctx, call)?)
    {
        return Ok(js.undefined());
    }
    let result = js.get(&prior, "result")?;
    if !js.is_undefined(&js.get(&result, "additionalContext")?)
        || js.equal(&js.get(&js.get(&prior, "result")?, "concludesTurn")?, &js.boolean(true))
        || js.equal(
            &js.opt_get(&definition(js, &ctx, call)?, "budgetExempt")?,
            &js.boolean(true),
        )
    {
        return Ok(js.undefined());
    }
    let call_id = js.global_call("String", &[js.get(call, "callId")?])?;
    js.call(&js.get(&ctx, "recoveredCallIds")?, "add", &[call_id])?;
    duplicate(js, &prior, &hooks)
}

fn definition<J: Js>(js: J, ctx: &J::Value, call: &J::Value) -> JsResult<J> {
    let tools = js.get(ctx, "tools")?;
    if js.nullish(&tools) {
        return Ok(js.undefined());
    }
    js.call(&tools, "get", &[js.get(call, "toolName")?])
}

fn duplicate<J: Js>(js: J, prior: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let result = js.get(prior, "result")?;
    let value = js.get(&result, "value")?;
    let detail = js.record(&[
        ("status", js.string("duplicate_of")),
        ("callId", js.get(prior, "callId")?),
        (
            "instruction",
            js.string(concat!(
                "This exact call already succeeded in this run. Use the retained result below; ",
                "do not call it again."
            )),
        ),
    ])?;
    let header = js.record(&[("type", js.string("text")), ("text", js.stringify(detail)?)])?;
    let content = js.get(&js.get(prior, "result")?, "content")?;
    let array = js.call(&js.global_value("Array")?, "from", &[content])?;
    js.call(&array, "unshift", &[header])?;
    let meta = overlay(
        js,
        js.get(&js.get(prior, "result")?, "meta")?,
        &[
            ("recovered", js.boolean(true)),
            ("duplicateOfCallId", js.get(prior, "callId")?),
        ],
    )?;
    js.call(
        hooks,
        "detachedFrozen",
        &[js.record(&[
            ("isError", js.boolean(false)),
            ("value", value),
            ("content", array),
            ("meta", meta),
        ])?],
    )
}
