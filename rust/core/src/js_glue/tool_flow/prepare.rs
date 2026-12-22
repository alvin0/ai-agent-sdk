use super::*;

pub(super) fn message<J: Js>(js: J, cause: J::Value) -> JsResult<J> {
    if js.is_instance(&cause, &live(js, "Error")?)? {
        let text = js.get_static(&cause, "message")?;
        if js.numeric(&js.get_static(&text, "length")?).is_some_and(|n| n > 0.) {
            return js.get_static(&cause, "message");
        }
    }
    let text = js.global_call("String", &[cause])?;
    Ok(if js.string_units(&text) == Some(0.) {
        js.string(label("/emptyMessage"))
    } else {
        text
    })
}

fn failure<J: Js>(js: J, hooks: &J::Value, key: &str, detail: J::Value) -> JsResult<J> {
    let part = |field: &str| js.string(label(&format!("/preparation/{key}/{field}")));
    let text = js.call_static(hooks, "concat", &[part("prefix"), detail, part("suffix")])?;
    let display = js.call_static(
        hooks,
        "concat",
        &[js.string(label("/preparation/display")), text.clone(), js.string("")],
    )?;
    let error = js.record_static(&[("message", text), ("code", part("code"))])?;
    let block = js.record_static(&[
        ("type", js.string(label("/preparation/contentType"))),
        ("text", display),
    ])?;
    js.record_static(&[
        ("isError", js.boolean(flag("/preparation/isError"))),
        ("error", error),
        ("content", js.array(&[block])?),
    ])
}

fn blocked<J: Js>(js: J, [context, policy, _]: [J::Value; 3]) -> JsResult<J> {
    // int32y preparation-effects.ts:30
    let reply = js.opt_call_labeled(&policy, ("rewritesArguments", "policy.rewritesArguments"), &[context])?;
    let permission = js.get_static(&policy, "permission")?;
    Ok(if js.nullish(&reply) {
        js.boolean(!js.is_undefined(&permission))
    } else {
        reply
    })
}

fn classify<J: Js>(js: J, options: &J::Value, tool: &J::Value, context: &J::Value) -> JsResult<J> {
    let args = js.get_static(context, "args")?;
    let policies = js.get_static(options, "interceptors")?;
    if !js.nullish(&policies)
        && js.truthy(&js.call_static(
            &policies,
            "some",
            &[bind_shared(js, "prepare-blocked", context, blocked)?],
        )?)
    {
        return Ok(js.string(label("/preparation/blocked")));
    }
    if js.is_undefined(&js.get_static(tool, "isConcurrencySafe")?) {
        return Ok(js.string(label("/preparation/unclassified")));
    }
    // int32y preparation-effects.ts:35
    let mode = match js.call_labeled(tool, ("isConcurrencySafe", "tool.isConcurrencySafe"), &[args]) {
        Ok(v) if js.equal(&v, &js.boolean(true)) => "parallel",
        Ok(_) => "exclusive",
        Err(error) => {
            js.caught(error)?;
            label("/preparation/classifierFailed")
        }
    };
    Ok(js.string(mode))
}

fn arguments<J: Js>(
    js: J,
    hooks: &J::Value,
    (options, tool): (&J::Value, &J::Value),
    raw: J::Value,
) -> JsResult<J, Result<J::Value, J::Value>> {
    let mut value = js.call_static(hooks, "materializeToolArgument", std::slice::from_ref(&raw))?;
    if js.is_undefined(&value) {
        let parsed = js.call_static(hooks, "parseRawArguments", &[raw])?;
        if !js.truthy(&js.get_static(&parsed, "ok")?) {
            return Ok(Err(failure(
                js,
                hooks,
                "malformed",
                js.get_static(&parsed, "message")?,
            )?));
        }
        value = js.get_static(&parsed, "value")?;
    }
    if js.is_undefined(&js.get_static(tool, "parse")?) {
        return Ok(Ok(value));
    }
    // int32y preparation-effects.ts:60
    match js.call_labeled(tool, ("parse", "tool.parse"), &[value]) {
        Ok(args) => Ok(Ok(args)),
        Err(error) => {
            let mut cause = js.caught(error)?;
            let public = js.get_static(options, "publicErrorsOnly")?;
            if js.truthy(&public) {
                cause = js.call_static(hooks, "publicToolException", &[cause, public])?
            }
            Ok(Err(failure(js, hooks, "invalid", message(js, cause)?)?))
        }
    }
}

pub(super) fn effects<J: Js>(js: J, [options, hooks, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let read = |key| js.get_static(&options, key);
    let catalog = read("catalog")?;
    let request = read("call")?;
    let position = read("position")?;
    let signal = read("signal")?;
    let parent = read("parentCallId")?;
    let logger = read("logger")?;
    let name = js.get_static(&request, "toolName")?;
    let id = js.get_static(&request, "callId")?;
    let raw = js.get_static(&request, "rawArguments")?;
    // int32y preparation-effects.ts:44
    let tool = js.call_labeled(&catalog, ("get", "catalog.get"), std::slice::from_ref(&name))?;
    let result = if js.is_undefined(&tool) {
        Err(failure(js, &hooks, "missing", name.clone())?)
    } else {
        arguments(js, &hooks, (&options, &tool), raw.clone())?
    };
    let context = js.call_static(&hooks, "position", &[position])?;
    let args = result.as_ref().ok().cloned().unwrap_or_else(|| js.undefined());
    for (key, value) in [
        ("callId", id),
        ("toolName", name),
        ("tool", tool.clone()),
        ("rawArguments", raw),
        ("args", args),
        ("signal", signal),
    ] {
        js.set_static(&context, key, &value)?;
    }
    optional(js, &context, "parentCallId", parent)?;
    optional(js, &context, "logger", logger)?;
    if let Err(error) = result {
        return js.record_static(&[
            ("options", options),
            ("context", context),
            ("argumentFailure", error),
            ("mode", js.string(label("/preparation/blocked"))),
        ]);
    }
    let mode = classify(js, &options, &tool, &context)?;
    js.record_static(&[("options", options), ("context", context), ("mode", mode)])
}

pub(super) enum Prepared<V> {
    Ready([V; 3]),
    Object(V),
}

pub(in crate::js_glue) fn call<J: Js>(js: J, input: [J::Value; 3]) -> JsResult<J> {
    match prepare(js, input)? {
        Prepared::Ready([call, tool, args]) => js.record_static(&[("call", call), ("tool", tool), ("args", args)]),
        Prepared::Object(error) => Ok(error),
    }
}

pub(super) fn prepare<J: Js>(js: J, [request, tool, parse_json]: [J::Value; 3]) -> JsResult<J, Prepared<J::Value>> {
    js.prefer_named_properties();
    let reject = |key, detail| {
        js.record_static(&[("error", js.record_static(&[(key, detail)])?)])
            .map(Prepared::Object)
    };
    if js.is_undefined(&tool) {
        return reject("missing", js.get_static(&request, "toolName")?);
    }
    let decode = || {
        // int32y tool-arguments.ts:24
        let text = js.call_labeled(
            &js.get_static(&request, "rawArguments")?,
            ("trim", "call.rawArguments.trim"),
            &[],
        )?;
        let raw = if js.truthy(&text) {
            text
        } else {
            js.string(label("/emptyArguments"))
        };
        // int32y tool-arguments.ts:25
        js.invoke(&parse_json, &js.undefined(), &[raw])
    };
    let value = match decode() {
        Ok(value) => value,
        Err(error) => return reject("decode", message(js, js.caught(error)?)?),
    };
    let parse = || {
        if js.truthy(&js.get_static(&tool, "parse")?) {
            // int32y tool-arguments.ts:30
            js.call_labeled(&tool, ("parse", "tool.parse"), &[value])
        } else {
            Ok(value)
        }
    };
    match parse() {
        Ok(args) => Ok(Prepared::Ready([request, tool, args])),
        Err(error) => reject("parse", message(js, js.caught(error)?)?),
    }
}

pub(super) fn failed<J: Js>(js: J, [error, api, _]: [J::Value; 3]) -> JsResult<J> {
    let get = |key| js.get_static(&api, key);
    let host = get("host")?;
    let tool = js.is_instance(&error, &js.get_static(&host, "ToolError")?)?;
    let fatal = tool && matches(js, &error, "disposition", "fatal")?;
    let cancelled = js.get_static(&get("signal")?, "aborted")?;
    let code = if tool && !fatal {
        js.get_static(&error, "code")?
    } else {
        js.undefined()
    };
    let input = js.record_static(&[
        ("tool", js.boolean(tool)),
        ("fatal", js.boolean(fatal)),
        ("cancelled", cancelled),
        ("code", code),
    ])?;
    let verdict = js.call_static(&host, "toolPolicy", &[js.string("executionFailure"), input])?;
    if matches(js, &verdict, "kind", "throw")? {
        return Err(js.throw(error));
    }
    let cancel = matches(js, &verdict, "kind", "cancel")?;
    let code = js.get_static(&verdict, "code")?;
    let text = if cancel {
        js.get_static(&verdict, "message")?
    } else {
        message(js, error)?
    };
    let detail = js.record_static(&[("code", code), ("message", text)])?;
    let extra = if cancel {
        js.undefined()
    } else {
        get("additionalContext")?
    };
    let result = js.record_static(&[("error", detail), ("additionalContext", extra)])?;
    if !cancel {
        // int32y tool-arguments.ts:48
        match js.opt_call_labeled(&get("tool")?, ("meta", "tool.meta"), &[js.undefined(), get("args")?]) {
            Ok(meta) => js.define(&result, "meta", &meta)?,
            Err(error) => {
                js.caught(error)?;
            }
        }
    }
    Ok(result)
}
