use super::*;

pub(super) fn continuation<J: Js>(js: J, result: J::Value) -> JsResult<J> {
    if js.equal(&js.get_static(&result, "isError")?, &js.boolean(true))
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
    if js.equal(&reply::field(js, &block, "type")?, &js.string("text")) {
        js.get_static(&block, "text")
    } else {
        Ok(js.string(label("/callbacks/emptyBlock")))
    }
}

// Preserve the two independent reads of feedback/content, including the
// intervening map and code getter. The second read is the public value.
fn accept<J: Js>(js: J, [state, verdict, _]: [J::Value; 3]) -> JsResult<J> {
    let kind = reply::field(js, &verdict, "kind")?;
    if js.equal(&kind, &js.string("accept")) {
        let result = js.get_object_static(&state, "input")?;
        reply::result(js, &js.get_object_static(&state, "host")?, &result)?;
        let fields = js.call_static(&state, "undefinedFields", std::slice::from_ref(&result))?;
        let accepted = js.record_static(&[("kind", js.string("accepted")), ("result", result)])?;
        optional(js, &accepted, "undefinedFields", fields)?;
        return returned(js, accepted);
    }
    // Every other word blocks the result.
    let replace = matches(js, &verdict, "kind", "replace")?;
    let text = |key, label| {
        let blocks = reply::field(js, &verdict, key)?;
        if js.nullish(&blocks) {
            reply::field(js, &blocks, "map")?;
        }
        js.call_labeled(&blocks, ("map", label), &[js.entry("tool-diagnostic", diagnostic)?])
    };
    let host = js.get_object_static(&state, "host")?;
    let output = if !replace {
        let message = text("feedback", "verdict.feedback.map")?;
        let block = js.record_static(&[("kind", js.string("block")), ("messageText", message)])?;
        optional(js, &block, "code", js.get_static(&verdict, "code")?)?;
        let feedback = js.get_static(&verdict, "feedback")?;
        let feedback = reply::authored(js, &host, &js.undefined(), Some(feedback))?;
        js.extend(&block, &[("feedback", feedback)])?;
        block
    } else {
        let message = if js.truthy(&js.get_static(&js.get_object_static(&state, "input")?, "isError")?) {
            text("content", "verdict.content.map")?
        } else {
            js.undefined()
        };
        let content = reply::field(js, &verdict, "content")?;
        let replaced = js.record_static(&[
            ("kind", js.string("replace")),
            ("messageText", message),
            ("content", content.clone()),
        ])?;
        let mut meta = js.get_static(&verdict, "meta")?;
        if !js.is_undefined(&meta) {
            meta = js.get_static(&verdict, "meta")?;
            js.extend(&replaced, &[("meta", meta.clone())])?;
        }
        let content = reply::authored(js, &host, &meta, Some(content))?;
        js.write_slot(&replaced, "content", &content)?;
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
        ("toolCallId", js.get_static(&call, "callId")?),
        ("toolName", js.get_static(&call, "toolName")?),
        ("args", js.get_static(&call, "args")?),
        ("turn", js.get_static(&call, "turn")?),
        ("step", js.get_static(&call, "step")?),
        ("result", js.get_object_static(&state, "result")?),
    ])?;
    let signal = js.get_static(&call, "signal")?;
    optional(js, &fields, "parentCallId", js.get_static(&call, "parentCallId")?)?;
    let start = js.get_object_static(&state, "startedAt")?;
    let end = if js.is_undefined(&start) {
        js.undefined()
    } else {
        js.call_static(&js.global_value("performance")?, "now", &[])?
    };
    let clock = js.record_static(&[("start", start), ("end", end)])?;
    let payload = js.record_static(&[("fields", fields), ("toolClock", clock)])?;
    let output = js.invoke(
        &js.get_object_static(&state, "notify")?,
        &js.undefined(),
        &[wave, payload, signal],
    )?;
    js.call_static(&state, "publish", &[review, output])
}

pub(super) fn start<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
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
    js.set_static(&state, "input", &input)?;
    js.set_static(&state, "result", &input)?;
    let context = js.get_object_static(&state, "context")?;
    let policies = js.get_object_static(&state, "policies")?;
    let mut next = js.entry("tool-default-review", |js, _| {
        promise(js, named(js, label("/reviewDefault/kind"))?)
    })?;
    next = js.call_static(&state, "wrapDefault", &[next])?;
    for index in indexes.into_iter().rev() {
        let policy = at(js, &policies, &index)?;
        let hook = js.opt_get_static(&policy, "after")?;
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
        reply::relabel(js, &reply::hook_fault(js, &s, cause)?, "throw")
    })?;
    let pending = js.call_static(&state, "observe", &[next, accepted, failure])?;
    js.call_static(&pending, "then", &[bind_shared(js, "tool-finish", &state, finish)?])
}
