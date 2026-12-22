use super::prepare::Prepared;
use super::*;

pub(super) fn classify<J: Js>(js: J, [tool, args, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let classify = || {
        let f = js.get(&tool, "isConcurrencySafe")?;
        if js.is_undefined(&f) {
            return Ok(js.boolean(flag("/callbacks/unclassified")));
        }
        // int32y tool-execution-result.ts:15
        js.call_labeled(&f, ("call", "classify.call"), &[tool, args])
    };
    Ok(js.boolean(classify().is_ok_and(|v| js.equal(&v, &js.boolean(true)))))
}

pub(super) fn outcome<J: Js>(js: J, [receipt, _, _]: [J::Value; 3]) -> JsResult<J> {
    let kind = js.get_object_static(&receipt, "kind")?;
    if js.equal(&kind, &js.string("result")) {
        js.record_static(&[
            ("kind", js.string(label("/callbacks/outcome/result"))),
            ("result", js.get_object_static(&receipt, "result")?),
        ])
    } else if js.equal(&kind, &js.string(label("/callbacks/fault"))) {
        js.record_static(&[
            ("kind", js.string(label("/callbacks/outcome/fault"))),
            ("error", js.get_object_static(&receipt, "error")?),
            ("diagnostic", js.get_object_static(&receipt, "diagnostic")?),
        ])
    } else {
        Ok(receipt)
    }
}

pub(super) fn add<J: Js>(js: J, [input, _, _]: [J::Value; 3]) -> JsResult<J> {
    if js.type_of(&input) == Type::String {
        js.array(&[js.record_static(&[("type", js.string("text")), ("text", input)])?])
    } else {
        Ok(input)
    }
}

pub(super) fn fault<J: Js>(js: J, [errors, cause, record]: [J::Value; 3]) -> JsResult<J> {
    let [kind, message, code] = js.read_slots(&record, ["type", "message", "code"])?;
    // run-engine-tools.ts toolFaultSink
    let length = js.call_labeled(&errors, ("push", "errors.push"), &[cause])?;
    let diagnostic = js.record_static(&[("type", kind), ("message", message)])?;
    if !js.is_undefined(&code) {
        js.write_slot(&diagnostic, "code", &code)?;
    }
    js.record_static(&[
        ("kind", js.string(label("/callbacks/fault"))),
        ("error", js.number(js.numeric(&length).unwrap_or_default() - 1.)),
        ("diagnostic", diagnostic),
    ])
}

fn render<J: Js>(js: J, [state, value, _]: [J::Value; 3]) -> JsResult<J> {
    let fields = js.read_slots(&state, ["expired", "host", "tool", "args"])?;
    finish(js, state, value, fields)
}

fn finish<J: Js>(js: J, state: J::Value, value: J::Value, [expired, host, tool, args]: [J::Value; 4]) -> JsResult<J> {
    if !js.nullish(&expired) && js.equal(&js.invoke(&expired, &js.undefined(), &[])?, &js.boolean(true)) {
        let detail = js.record_static(&[
            ("code", js.string(label("/cancelled/code"))),
            ("message", js.string(label("/cancelled/message"))),
        ])?;
        return js.record_static(&[("error", detail)]);
    }
    let facts = if js.is_undefined(&value) {
        0
    } else {
        descriptor_facts(js, &host, &value)?
    };
    if facts != 0 {
        return js.record_static(&[
            ("facts", js.number(f64::from(facts))),
            ("uncapturedTool", js.call_static(&host, "name", &[tool])?),
        ]);
    }
    // run-engine-tools.ts port.render samples concludesTurn before the render hook.
    let omit = js.get_static(&tool, "omitResultValue")?;
    let result = js.call_static(
        &host,
        "result",
        &[state.clone(), js.number(0.), value.clone(), omit.clone()],
    )?;
    let pair = [value, args];
    let hooks = || {
        let content = js.opt_call_labeled(&tool, ("render", "tool.render"), &pair)?;
        let meta = js.opt_call_labeled(&tool, ("meta", "tool.meta"), &pair)?;
        Ok((content, meta))
    };
    match hooks() {
        Ok((content, meta)) => {
            js.write_slot(&result, "content", &content)?;
            js.write_slot(&result, "meta", &meta)?;
        }
        Err(error) => {
            let cause = js.caught(error)?;
            if js.truthy(&omit) {
                js.write_slot(&result, "value", &js.undefined())?;
            }
            js.write_slot(
                &result,
                "concludesTurn",
                &js.get_object_static(&state, "concludesTurn")?,
            )?;
            js.write_slot(&result, "renderError", &prepare::message(js, cause)?)?;
        }
    }
    Ok(result)
}

pub(super) fn execute<J: Js>(js: J, [prepared, frame, host]: [J::Value; 3]) -> JsResult<J> {
    run(
        js,
        Prepared::Object(prepared),
        host,
        js.read_slots(&frame, ["0", "1", "2", "3", "4", "5"])?,
    )
}

pub(super) fn run<J: Js>(
    js: J,
    prepared: Prepared<J::Value>,
    host: J::Value,
    [turn, step, signal, expired, run, caller]: [J::Value; 6],
) -> JsResult<J> {
    js.prefer_named_properties();
    let [call, tool, args] = match prepared {
        Prepared::Ready(fields) => fields,
        Prepared::Object(prepared) if js.has(&prepared, "error")? => {
            let output = js.object()?;
            js.spread(&output, prepared)?;
            js.set(&output, "admitted", &js.boolean(flag("/callbacks/admittedFailure")))?;
            return Ok(output);
        }
        Prepared::Object(prepared) => js.read_slots(&prepared, ["call", "tool", "args"])?,
    };
    let any = js.get_static(&live(js, "AbortSignal")?, "any")?;
    let body = if js.type_of(&any) == Type::Function && !js.equal(&caller, &js.string("caller")) {
        // run-engine-tools.ts port.isolate reads the live member again.
        js.call_static(&host, "isolate", std::slice::from_ref(&signal))?
    } else {
        signal.clone()
    };
    let state = js.call_static(&host, "state", &[js.boolean(false)])?;
    // Only suspended or failed calls need a heap frame visible to a later entry.
    let retain = || -> JsResult<J, ()> {
        for (key, v) in [
            ("host", &host),
            ("tool", &tool),
            ("args", &args),
            ("signal", &signal),
            ("expired", &expired),
        ] {
            js.write_slot(&state, key, v)?;
        }
        Ok(())
    };
    let launch = || -> JsResult<J, (J::Value, bool)> {
        let value = js.call_static(
            &host,
            "invoke",
            &[state.clone(), call, tool.clone(), args.clone(), body, run, turn, step],
        )?;
        if js.type_of(&value) == Type::Object && js.has(&value, "then")? {
            retain()?;
            return Ok((adopt(js, &state, value)?, true));
        }
        Ok((value, false))
    };
    match launch() {
        Ok((pending, true)) => Ok(pending),
        Ok((value, false)) => finish(js, state, value, [expired, host, tool, args]),
        Err(error) => {
            let cause = js.caught(error)?;
            retain()?;
            fail(js, [state, cause, js.undefined()])
        }
    }
}

fn fail<J: Js>(js: J, [state, cause, _]: [J::Value; 3]) -> JsResult<J> {
    prepare::failed(js, [cause, state, js.undefined()])
}

fn adopt<J: Js>(js: J, state: &J::Value, value: J::Value) -> JsResult<J> {
    let pending = promise(js, value)?;
    let then = js.get_static(&pending, "then")?;
    js.invoke(
        &then,
        &pending,
        &[
            bind_shared(js, "body-render", state, render)?,
            bind_shared(js, "body-fail", state, fail)?,
        ],
    )
}
