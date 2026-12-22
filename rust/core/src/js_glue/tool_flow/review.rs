use super::*;

pub(super) fn continuation<J: Js>(js: J, result: J::Value) -> JsResult<J> {
    if js.equal(&js.get(&result, "isError")?, &js.boolean(true))
        | js.truthy(&js.call_static(
            &live(js, "Object")?,
            "hasOwn",
            &[result.clone(), js.string(label("/callbacks/continueValue"))],
        )?)
    {
        return Ok(result);
    }
    let copy = js.object()?;
    js.spread(&copy, result)?;
    js.set(&copy, label("/callbacks/continueValue"), &js.undefined())?;
    Ok(copy)
}

fn returned<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.record_static(&[("kind", js.string("return")), ("value", value)])
}

fn diagnostic<J: Js>(js: J, [block, _, _]: [J::Value; 3]) -> JsResult<J> {
    if matches(js, &block, "type", "text")? {
        js.get(&block, "text")
    } else {
        Ok(js.string(label("/callbacks/emptyBlock")))
    }
}

// Preserve the two independent reads of feedback/content, including the
// intervening map and code getter. The second read is the public value.
fn accept<J: Js>(js: J, [state, verdict, _]: [J::Value; 3]) -> JsResult<J> {
    if matches(js, &verdict, "kind", "accept")? {
        return returned(js, named(js, label("/reviewDefault/kind"))?);
    }
    let replace = matches(js, &verdict, "kind", "replace")?;
    let text = |key| {
        js.call(
            &js.get(&verdict, key)?,
            "map",
            &[js.entry("tool-diagnostic", diagnostic)?],
        )
    };
    let output = if !replace {
        let message = text("feedback")?;
        let block = js.record_static(&[("kind", js.string("block")), ("messageText", message)])?;
        optional(js, &block, "code", js.get(&verdict, "code")?)?;
        js.define(&block, "feedback", &js.get(&verdict, "feedback")?)?;
        block
    } else {
        let message = if js.truthy(&js.get(&js.get_object_static(&state, "input")?, "isError")?) {
            text("content")?
        } else {
            js.undefined()
        };
        let replaced = js.record_static(&[
            ("kind", js.string("replace")),
            ("messageText", message),
            ("content", js.get(&verdict, "content")?),
        ])?;
        if !js.is_undefined(&js.get(&verdict, "meta")?) {
            js.define(&replaced, "meta", &js.get(&verdict, "meta")?)?;
        }
        replaced
    };
    returned(js, output)
}

fn finish<J: Js>(js: J, [state, review, _]: [J::Value; 3]) -> JsResult<J> {
    let wave = js.get_object_static(&state, "wave")?;
    if js.is_undefined(&wave) || matches(js, &review, "kind", "throw")? {
        return js.record_static(&[("review", review)]);
    }
    let call = js.get_object_static(&state, "context")?;
    let fields = js.record_static(&[
        ("toolCallId", js.get(&call, "callId")?),
        ("toolName", js.get(&call, "toolName")?),
        ("args", js.get(&call, "args")?),
        ("turn", js.get(&call, "turn")?),
        ("step", js.get(&call, "step")?),
        ("result", js.get_object_static(&state, "result")?),
    ])?;
    let signal = js.get(&call, "signal")?;
    optional(js, &fields, "parentCallId", js.get(&call, "parentCallId")?)?;
    let start = js.get_object_static(&state, "startedAt")?;
    let end = if js.is_undefined(&start) {
        js.undefined()
    } else {
        js.call(&js.global_value("performance")?, "now", &[])?
    };
    let clock = js.record_static(&[("start", start), ("end", end)])?;
    let payload = js.record_static(&[("fields", fields), ("toolClock", clock)])?;
    let output = js.invoke(
        &js.get_object_static(&state, "notify")?,
        &js.undefined(),
        &[wave, payload, signal],
    )?;
    js.call(&state, "publish", &[review, output])
}

pub(super) fn start<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let indexes = js.elements(&js.get_object_static(&state, "indexes")?)?;
    if indexes.is_empty() {
        if js.is_undefined(&js.get_object_static(&state, "wave")?) {
            return js.record_static(&[("review", returned(js, named(js, label("/reviewDefault/kind"))?)?)]);
        }
        return finish(
            js,
            [
                state,
                returned(js, named(js, label("/reviewDefault/kind"))?)?,
                js.undefined(),
            ],
        );
    }
    let input = continuation(js, js.get_object_static(&state, "result")?)?;
    js.set(&state, "input", &input)?;
    let context = js.get_object_static(&state, "context")?;
    let policies = js.get_object_static(&state, "policies")?;
    let mut next = js.entry("tool-default-review", |js, _| {
        promise(js, named(js, label("/reviewDefault/kind"))?)
    })?;
    next = js.call_static(&state, "wrapDefault", &[next])?;
    for index in indexes.into_iter().rev() {
        let policy = at(js, &policies, &index)?;
        let hook = js.opt_get(&policy, "after")?;
        if js.is_undefined(&hook) {
            return Err(js.error("Error", missing("after")));
        }
        let link = js.record_static(&[
            ("hook", hook),
            ("policy", policy),
            ("context", context.clone()),
            ("input", input.clone()),
            ("next", next),
        ])?;
        next = bind_shared(js, "tool-review-link", &link, |js, [s, _, _]| {
            let read = |key| js.get_object_static(&s, key);
            let hook = read("hook")?;
            let method = js.get_static(&hook, "call")?;
            js.invoke(
                &method,
                &hook,
                &[read("policy")?, read("context")?, read("input")?, read("next")?],
            )
            // int32y run-tool-after.ts:26
            .or_else(|e| js.member_failure(&method, "callback.call", e))
        })?;
        next = js.call_static(&state, "wrapLink", &[next])?;
    }
    let accepted = bind_shared(js, "tool-accept", &state, accept)?;
    let failure = bind_shared(js, "tool-review-error", &state, |js, [s, cause, _]| {
        let errors = js.get_object_static(&s, "errors")?;
        let length = js.call_static(&errors, "push", &[cause])?;
        js.record_static(&[
            ("kind", js.string("throw")),
            ("error", js.number(js.numeric(&length).unwrap_or_default() - 1.)),
        ])
    })?;
    let pending = js.call(&state, "observe", &[next, accepted, failure])?;
    js.call(&pending, "then", &[bind_shared(js, "tool-finish", &state, finish)?])
}
