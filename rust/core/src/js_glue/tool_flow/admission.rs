//! Program admission and identity-scoped facts for the turn catalog.
use super::*;

pub(super) fn admit<J: Js>(js: J, [value, action, _]: [J::Value; 3]) -> JsResult<J> {
    let plan = if js.has(&action, "op")? {
        js.get_static(&js.get_static(&action, "args")?, "0")?
    } else {
        action.clone()
    };
    if js.truthy(&js.get_static(&plan, "error")?) {
        let range = live(js, "RangeError")?;
        let ty = live(js, "TypeError")?;
        let error = js.get_static(&plan, "error")?;
        let class = if js.equal(&js.get_static(&error, "name")?, &js.string("RangeError")) {
            range
        } else {
            ty
        };
        let message = js.get_static(&js.get_static(&plan, "error")?, "message")?;
        return Err(js.throw(js.construct(&class, &[message])?));
    }
    js.record_static(&[("value", value), ("plan", plan), ("action", action)])
}

pub(super) fn facts<J: Js>(js: J, [state, tool, _]: [J::Value; 3]) -> JsResult<J> {
    let rows = js.get_static(&state, "rows")?;
    // run-program-capabilities.ts:74
    let cached = js.call_labeled(&rows, ("get", "rows.get"), std::slice::from_ref(&tool))?;
    if js.truthy(&cached) {
        return Ok(cached);
    }
    let one = std::slice::from_ref(&tool);
    let name = js.get_static(&tool, "name")?;
    // run-program-capabilities.ts:60
    let source = js.call_labeled(
        &js.get_static(&state, "sourceOfTool")?,
        ("get", "sourceOfTool.get"),
        one,
    )?;
    let generated = js.invoke(&js.get_static(&state, "isGeneratedControl")?, &js.undefined(), one)?;
    let generation = js.invoke(&js.get_static(&state, "generation")?, &js.undefined(), one)?;
    let [context, description, parameters, schema] = js.read_slots(
        &tool,
        [
            "experimentalProgramContext",
            "description",
            "parameters",
            "experimentalOutputSchema",
        ],
    )?;
    let row = js.record_static(&[
        ("name", name),
        ("source", source),
        ("generated", generated),
        ("generation", generation),
        ("context", js.boolean(!js.is_undefined(&context))),
        ("description", description),
        ("parameters", parameters),
        ("outputSchema", schema),
    ])?;
    // run-program-capabilities.ts:77
    js.call_labeled(&rows, ("set", "rows.set"), &[tool, row.clone()])?;
    Ok(row)
}

// Keep the async method's name, arity, destructuring and finally in the host.
// The handle belongs to that single invocation, including broker failures.
pub(super) fn question<J: Js>(js: J, [handle, host, signal]: [J::Value; 3]) -> JsResult<J> {
    let json = live(js, "JSON")?;
    let parse = js.get_static(&json, "parse")?;
    // run-program-question.ts:30
    let packet = js.call_labeled(&handle, ("request", "handle.request"), &[])?;
    let request = js
        .invoke(&parse, &json, &[packet])
        .or_else(|e| js.member_failure(&parse, "JSON.parse", e))?;
    let [broker, timeout, run] = js.read_slots(&host, ["broker", "timeoutMs", "runUserInputEffect"])?;
    js.invoke(&run, &js.undefined(), &[broker, request, timeout, signal])
}

pub(super) fn reply<J: Js>(js: J, [handle, receipt, conclude]: [J::Value; 3]) -> JsResult<J> {
    let json = live(js, "JSON")?;
    let parse = js.get_static(&json, "parse")?;
    let receive = js.get_static(&handle, "receive")?;
    // run-program-question.ts:32
    let encoded = js.call_labeled(&live(js, "JSON")?, ("stringify", "JSON.stringify"), &[receipt])?;
    let packet = js
        .invoke(&receive, &handle, &[encoded])
        .or_else(|e| js.member_failure(&receive, "handle.receive", e))?;
    let result = js
        .invoke(&parse, &json, &[packet])
        .or_else(|e| js.member_failure(&parse, "JSON.parse", e))?;
    if js.equal(&js.get_static(&result, "kind")?, &js.string("failed")) {
        let class = live(js, "Error")?;
        return Err(js.throw(js.construct(&class, &[js.get_static(&result, "message")?])?));
    }
    if js.equal(&js.get_static(&result, "kind")?, &js.string("conclude")) && !js.nullish(&conclude) {
        js.invoke(&conclude, &js.undefined(), &[])
            .or_else(|e| js.member_failure(&conclude, "concludeTurn", e))?;
    }
    js.get_static(&result, "value")
}
