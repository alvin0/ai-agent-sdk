use super::*;

fn allocate<J: Js>(js: J, state: &J::Value, label: &str) -> JsResult<J> {
    let id = js.get_object_static(state, "next")?;
    let n = js.numeric(&id).unwrap_or_default();
    js.set_static(state, "next", &js.number(n + 1.))?;
    if n > CONTRACT
        .get("limit")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or_default()
    {
        return Err(js.error("RangeError", missing(label)));
    }
    Ok(id)
}

pub(super) fn generation<J: Js>(js: J, [state, tool, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let ids = js.get_object_static(&state, "ids")?;
    let key = js.call_static(&ids, "get", std::slice::from_ref(&tool))?;
    if !js.is_undefined(&key) {
        return Ok(key);
    }
    let id = allocate(js, &state, "generation")?;
    js.call_static(&ids, "set", &[tool, id.clone()])?;
    Ok(id)
}

pub(super) fn source<J: Js>(js: J, [state, name, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let index = js.call_static(
        &js.get_object_static(&state, "byName")?,
        "get",
        std::slice::from_ref(&name),
    )?;
    if js.is_undefined(&index) {
        return Ok(js.undefined());
    }
    let host = js.get_object_static(&state, "host")?;
    let question = js.get_static(&host, "question")?;
    let current = if js.equal(&js.opt_get_static(&question, "name")?, &name) {
        question
    } else {
        js.call_static(&host, "source", &[name])?
    };
    if js.is_undefined(&current) {
        return Ok(js.undefined());
    }
    let id = js.call_static(&host, "generation", &[current])?;
    js.record_static(&[("tool", index), ("generation", id)])
}

pub(super) fn plain<J: Js>(js: J, [state, name, index]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let tool = at(js, &js.get_object_static(&state, "tools")?, &index)?;
    let ok = !js.is_undefined(&tool)
        && js.truthy(&js.call_static(
            &js.get_object_static(&state, "captured")?,
            "has",
            std::slice::from_ref(&tool),
        )?)
        && !js.has(&tool, "parse")?
        && !js.has(&tool, "isConcurrencySafe")?
        && !js.has(&tool, "awaitsPerson")?
        && js.equal(
            &js.opt_call(&js.get_object_static(&state, "host")?, "plainSource", &[name])?,
            &tool,
        );
    Ok(js.boolean(ok))
}

fn lookup<J: Js>(js: J, state: &J::Value, key: J::Value) -> JsResult<J> {
    let row = js.call_static(&js.get_object_static(state, "slots")?, "get", &[key])?;
    if js.is_undefined(&row) {
        return Err(js.error("Error", missing("value")));
    }
    Ok(row)
}

fn store<J: Js>(js: J, state: &J::Value, tool: J::Value, context: J::Value) -> JsResult<J> {
    let id = allocate(js, state, "argument")?;
    let row = js.record_static(&[("tool", tool), ("context", context)])?;
    js.call_static(&js.get_object_static(state, "slots")?, "set", &[id.clone(), row])?;
    Ok(id)
}

pub(super) fn context<J: Js>(js: J, [state, id, _]: [J::Value; 3]) -> JsResult<J> {
    js.get_object_static(&lookup(js, &state, id)?, "context")
}

pub(super) fn parse<J: Js>(js: J, [tool, value, _]: [J::Value; 3]) -> JsResult<J> {
    let parser = js.get_static(&tool, "parse")?;
    if js.is_undefined(&parser) {
        return Ok(value);
    }
    // int32y program-handles.ts:55
    js.call_labeled(&parser, ("call", "parse.call"), &[tool, value])
}

pub(super) fn replace<J: Js>(js: J, [state, id, value]: [J::Value; 3]) -> JsResult<J> {
    let row = lookup(js, &state, id)?;
    let tool = js.get_object_static(&row, "tool")?;
    let context = js.get_object_static(&row, "context")?;
    let args = parse(js, [js.get_object_static(&tool, "tool")?, value, js.undefined()])?;
    let copy = |source| -> JsResult<J> {
        let out = js.object()?;
        js.spread(&out, source)?;
        js.set_static(&out, "args", &args)?;
        Ok(out)
    };
    store(js, &state, copy(tool)?, copy(context)?)
}

pub(super) fn prepare<J: Js>(js: J, [state, index, call]: [J::Value; 3]) -> JsResult<J> {
    let read = |k| js.get_object_static(&state, k);
    let raw = at(js, &read("tools")?, &index)?;
    let prepared = prepare::call(js, [call.clone(), raw, js.get_static(&state, "parseJson")?])?;
    if js.has(&prepared, "error")? {
        return js.record_static(&[
            ("kind", js.string("failed")),
            ("error", js.get_static(&prepared, "error")?),
        ]);
    }
    let ctx = js.object()?;
    js.spread(&ctx, read("position")?)?;
    js.spread(&ctx, call)?;
    let tool = js.get_static(&prepared, "tool")?;
    let args = js.get_static(&prepared, "args")?;
    js.set_static(&ctx, "parentCallId", &js.get_static(&read("parent")?, "callId")?)?;
    js.set_static(&ctx, "signal", &read("execution")?)?;
    js.set_static(&ctx, "tool", &tool)?;
    js.set_static(&ctx, "args", &args)?;
    let id = store(js, &state, prepared, ctx)?;
    let mode = body::classify(js, [tool, args, js.undefined()])?;
    js.record_static(&[("kind", js.string("ready")), ("args", id), ("mode", mode)])
}

pub(super) fn plain_body<J: Js>(js: J, [state, index, parameters]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let call = js.get_object_static(&parameters, "call")?;
    let tool = at(js, &js.get_object_static(&state, "tools")?, &index)?;
    if js.is_undefined(&tool) {
        return Err(js.error("Error", missing("tool")));
    }
    let args = js.get_static(&call, "args")?;
    let row = js.record_static(&[("tool", tool), ("call", call), ("args", args)])?;
    body(js, &state, row, js.get_object_static(&parameters, "timeout")?)
}

fn notify_end<J: Js>(js: J, notify: &J::Value) -> JsResult<J> {
    if !js.nullish(notify) {
        js.invoke(notify, &js.undefined(), &[js.boolean(false)])?;
    }
    Ok(js.undefined())
}

pub(super) fn execute<J: Js>(js: J, [state, id, deadline]: [J::Value; 3]) -> JsResult<J> {
    let row = lookup(js, &state, id)?;
    let tool = js.get_object_static(&row, "tool")?;
    let notify = if js.truthy(&js.get_static(&js.get_static(&tool, "tool")?, "awaitsPerson")?) {
        js.get_object_static(&state, "notify")?
    } else {
        js.undefined()
    };
    if !js.nullish(&notify) {
        js.invoke(&notify, &js.undefined(), &[js.boolean(true)])?;
    }
    let result = match body(js, &state, tool, deadline) {
        Ok(value) => value,
        Err(error) => {
            notify_end(js, &notify)?;
            return Err(error);
        }
    };
    if !js.is_instance(&result, &live(js, "Promise")?)? {
        notify_end(js, &notify)?;
    } else if js.truthy(&notify) {
        let done = bind_shared(js, "program-done", &notify, |js, [notify, _, _]| {
            notify_end(js, &notify)
        })?;
        return js.call_static(&result, "finally", &[done]);
    }
    Ok(result)
}

fn completed<J: Js>(js: J, [result, _, _]: [J::Value; 3]) -> JsResult<J> {
    js.record_static(&[("kind", js.string("result")), ("result", result)])
}

fn body<J: Js>(js: J, state: &J::Value, tool: J::Value, deadline: J::Value) -> JsResult<J> {
    let run = || {
        if !js.is_undefined(&deadline) {
            let value = js.call_static(state, "deadline", &[tool, deadline])?;
            if js.is_instance(&value, &live(js, "Promise")?)? {
                return js.call_static(&value, "catch", &[js.get_object_static(state, "fault")?]);
            }
            return Ok(value);
        }
        let value = js.call_static(state, "run", &[tool])?;
        if js.is_instance(&value, &live(js, "Promise")?)? {
            return js.call_static(
                &value,
                "then",
                &[
                    js.entry("program-completed", completed)?,
                    js.get_object_static(state, "fault")?,
                ],
            );
        }
        completed(js, [value, js.undefined(), js.undefined()])
    };
    run().or_else(|e| js.call_static(state, "fault", &[js.caught(e)?]))
}

pub(super) fn around<J: Js>(js: J, [state, id, deadline]: [J::Value; 3]) -> JsResult<J> {
    let result = execute(js, [state.clone(), id, deadline])?;
    let map = js.get_object_static(&state, "aroundOutcome")?;
    if js.is_instance(&result, &live(js, "Promise")?)? {
        return js.call_static(&result, "then", &[map]);
    }
    js.invoke(&map, &js.undefined(), &[result])
}

pub(super) fn approval<J: Js>(js: J, [state, call, reason]: [J::Value; 3]) -> JsResult<J> {
    let position = js.get_object_static(&state, "position")?;
    let fields = js.record_static(&[
        ("callId", js.get_static(&call, "callId")?),
        ("toolName", js.get_static(&call, "toolName")?),
        ("args", js.get_static(&call, "args")?),
        ("turn", js.get_static(&position, "turn")?),
        ("step", js.get_static(&position, "step")?),
    ])?;
    js.copy_defined(&fields, &position, &["runId", "conversationId"])?;
    optional(js, &fields, "reason", reason)?;
    let request = js.call_static(&state, "createApprovalRequest", &[fields])?;
    let broker = js.get_object_static(&state, "broker")?;
    let method = js.get_static(&broker, "request")?;
    let pending = js
        .invoke(&method, &broker, &[request.clone(), js.get_static(&call, "signal")?])
        // int32y run-program-host.ts:96
        .or_else(|e| js.member_failure(&method, "broker.request", e))?;
    js.record_static(&[("request", request), ("pending", pending)])
}

pub(super) fn policy<J: Js>(js: J, [state, cap, registration]: [J::Value; 3]) -> JsResult<J> {
    if !js.is_undefined(&registration) {
        let pos = js.get_object_static(&state, "position")?;
        let life = js.record_static(&[
            ("registration", registration),
            ("conversationId", js.get_static(&pos, "conversationId")?),
        ])?;
        js.copy_defined(&life, &pos, &["runId"])?;
        js.set_static(&cap, "lifecycle", &life)?;
    }
    if !js.is_undefined(&js.get_object_static(&state, "broker")?) {
        js.set_static(&cap, "approve", &bind_shared(js, "program-approve", &state, approval)?)?;
    }
    Ok(cap)
}
