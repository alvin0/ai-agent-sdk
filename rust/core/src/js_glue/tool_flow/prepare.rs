use super::*;

pub(super) fn message<J: Js>(js: J, cause: J::Value) -> JsResult<J> {
    if js.is_instance(&cause, &live(js, "Error")?)? {
        let text = js.get_static(&cause, "message")?;
        let units = match js.string_units(&text) {
            None => js.numeric(&js.get_static(&text, "length")?),
            units => units,
        };
        if units.is_some_and(|n| n > 0.) {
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

#[derive(Clone, Copy)]
enum Failure {
    Missing,
    Malformed,
    Invalid,
}

impl Failure {
    /// Code, prefix and suffix.
    const fn paths(self) -> [&'static str; 3] {
        match self {
            Self::Missing => [
                "/preparation/missing/code",
                "/preparation/missing/prefix",
                "/preparation/missing/suffix",
            ],
            Self::Malformed => [
                "/preparation/malformed/code",
                "/preparation/malformed/prefix",
                "/preparation/malformed/suffix",
            ],
            Self::Invalid => [
                "/preparation/invalid/code",
                "/preparation/invalid/prefix",
                "/preparation/invalid/suffix",
            ],
        }
    }

    /// The fixed texts of the failure. All calls share one record of them.
    fn texts<J: Js>(self, js: J) -> JsResult<J> {
        js.shared(("prepare.texts", self as usize), || {
            let [code, prefix, suffix] = self.paths().map(|path| js.string(label(path)));
            js.record_static(&[
                ("isError", js.boolean(flag("/preparation/isError"))),
                ("code", code),
                ("type", js.string(label("/preparation/contentType"))),
                ("display", js.string(label("/preparation/display"))),
                ("prefix", prefix),
                ("suffix", suffix),
            ])
        })
    }
}

fn failure<J: Js>(js: J, hooks: &J::Value, kind: Failure, detail: J::Value) -> JsResult<J> {
    // One call builds the public failure. The detail can hold a lone surrogate,
    // so the host joins the texts that are chosen here.
    js.call_static(hooks, "failure", &[kind.texts(js)?, detail])
}

fn blocked<J: Js>(js: J, [context, policy, _]: [J::Value; 3]) -> JsResult<J> {
    // int32y preparation-effects.ts:30
    let reply = js.opt_call_labeled(&policy, ("rewritesArguments", "policy.rewritesArguments"), &[context])?;
    let permission = js.get_static(&policy, "permission")?;
    let explicit = (!js.nullish(&reply)).then(|| js.truthy(&reply));
    Ok(js.boolean(crate::permission::rewrites_arguments(
        explicit,
        !js.is_undefined(&permission),
    )))
}

fn classify<J: Js>(js: J, options: &J::Value, tool: &J::Value, [context, args]: [&J::Value; 2]) -> JsResult<J> {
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
    let mode = match js.call_labeled(
        tool,
        ("isConcurrencySafe", "tool.isConcurrencySafe"),
        std::slice::from_ref(args),
    ) {
        Ok(v) => match crate::run_engine::execution::execution_mode_of(Some(js.equal(&v, &js.boolean(true)))) {
            crate::run_engine::ToolMode::Parallel => "parallel",
            crate::run_engine::ToolMode::Exclusive => "exclusive",
        },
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
    request: &J::Value,
) -> JsResult<J, Result<J::Value, J::Value>> {
    let [mut reply] = js.read_slots(request, ["2"])?;
    if js.is_undefined(&reply) {
        let [raw] = js.read_slots(request, ["1"])?;
        let parsed = js.call_static(hooks, "parseRawArguments", &[raw])?;
        if !js.truthy(&js.get_static(&parsed, "ok")?) {
            return Ok(Err(failure(
                js,
                hooks,
                Failure::Malformed,
                js.get_static(&parsed, "message")?,
            )?));
        }
        // int32y preparation-effects.ts:60
        reply = js.call_static(hooks, "parse", &[tool.clone(), js.get_static(&parsed, "value")?])?;
    }
    let [parsed, mut outcome] = js.read_slots(&reply, ["0", "1"])?;
    if js.truthy(&parsed) {
        return Ok(Ok(outcome));
    }
    let public = js.get_static(options, "publicErrorsOnly")?;
    if js.truthy(&public) {
        outcome = js.call_static(hooks, "publicToolException", &[outcome, public])?
    }
    Ok(Err(failure(js, hooks, Failure::Invalid, message(js, outcome)?)?))
}

pub(super) fn effects<J: Js>(js: J, [options, tool, request, build, hooks]: [J::Value; 5]) -> JsResult<J> {
    let result = if js.is_undefined(&tool) {
        let [name] = js.read_slots(&request, ["0"])?;
        Err(failure(js, &hooks, Failure::Missing, name)?)
    } else {
        arguments(js, &hooks, (&options, &tool), &request)?
    };
    let args = result.as_ref().ok().cloned().unwrap_or_else(|| js.undefined());
    let context = js.invoke(&build, &js.undefined(), &[tool.clone(), args.clone()])?;
    if let Err(error) = result {
        return js.record_static(&[
            ("options", options),
            ("context", context),
            ("argumentFailure", error),
            ("mode", js.string(label("/preparation/blocked"))),
        ]);
    }
    let mode = classify(js, &options, &tool, [&context, &args])?;
    js.record_static(&[("options", options), ("context", context), ("mode", mode)])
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
        from_body(js, &host, &api, &result)?;
    }
    Ok(result)
}

pub(super) fn from_body<J: Js>(js: J, host: &J::Value, state: &J::Value, result: &J::Value) -> JsResult<J, ()> {
    let wrapped = js.truthy(&js.get_static(state, "wrapped")?);
    if !crate::run_engine::execution::needs_failure_meta(true, false, wrapped) {
        return Ok(());
    }
    let [tool, args] = js.read_slots(state, ["tool", "args"])?;
    failure_metadata(js, host, (&tool, args), result)
}

pub(super) fn after_around<J: Js>(js: J, [context, result, _]: [J::Value; 3]) -> JsResult<J> {
    let failed = js.truthy(&js.get_static(&result, "isError")?);
    let supplied = failed && !js.is_undefined(&js.get_static(&result, "meta")?);
    if !crate::run_engine::execution::needs_failure_meta(failed, supplied, false) {
        return Ok(result);
    }
    let [tool, args] = js.read_slots(&context, ["tool", "args"])?;
    match js.opt_call_labeled(&tool, ("meta", "tool.meta"), &[js.undefined(), args]) {
        Ok(meta) if !js.is_undefined(&meta) => {
            let copy = js.object()?;
            js.spread(&copy, result)?;
            js.define(&copy, "meta", &meta)?;
            Ok(copy)
        }
        Ok(_) => Ok(result),
        Err(error) => {
            js.caught(error)?;
            Ok(result)
        }
    }
}

fn failure_metadata<J: Js>(
    js: J,
    host: &J::Value,
    (tool, args): (&J::Value, J::Value),
    result: &J::Value,
) -> JsResult<J, ()> {
    match js.opt_call_labeled(tool, ("meta", "tool.meta"), &[js.undefined(), args]) {
        Ok(meta) => match reply::authored(js, host, &meta, None) {
            Ok(_) => js.extend(result, &[("meta", meta)])?,
            Err(error) => reply::unshared(js, (host, result), meta, error)?,
        },
        Err(error) => {
            js.caught(error)?;
        }
    }
    Ok(())
}
