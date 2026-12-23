use super::*;
fn resolve<J: Js>(js: J, owner: J::Value, values: &[J::Value]) -> JsResult<J> {
    let [epoch, request, verdict] = values else {
        return Err(js.error("TypeError", "resolve"));
    };
    let pending = take(js, &owner, request.clone(), epoch.clone())?;
    if matches(js, verdict, "kind", "failure")? {
        return reject(js, &owner, &pending, verdict);
    }
    let value = if matches(js, verdict, "kind", "decision")? {
        js.get_static(verdict, "value")?
    } else {
        before::invalid(js)?
    };
    js.call_static(&pending, "resolve", &[value])
}

fn hook<J: Js>(js: J, owner: J::Value, values: &[J::Value]) -> JsResult<J> {
    let [wave, args, reason, by] = values else {
        return Err(js.error("TypeError", "hook"));
    };
    let cap = js.get_static(&owner, "cap")?;
    let host = js.get_static(&cap, "lifecycle")?;
    if js.is_undefined(&host) {
        return Err(js.error("Error", missing("hook")));
    }
    let call = js.call_static(&cap, "context", std::slice::from_ref(args))?;
    let run = js.get_static(&host, "runId")?;
    let conversation = js.get_static(&host, "conversationId")?;
    let id = js.get_static(&call, "callId")?;
    let name = js.get_static(&call, "toolName")?;
    let parent = js.get_static(&call, "parentCallId")?;
    let turn = js.get_static(&call, "turn")?;
    let step = js.get_static(&call, "step")?;
    let input = js.get_static(&call, "args")?;
    let raw = js.get_static(&call, "rawArguments")?;
    let fields = js.record_static(&[
        ("toolCallId", id),
        ("toolName", name),
        ("args", input),
        ("turn", turn),
        ("step", step),
    ])?;
    optional(js, &fields, "runId", run)?;
    optional(js, &fields, "conversationId", conversation)?;
    optional(js, &fields, "parentCallId", parent)?;
    if matches(js, wave, "event", label("/payloadRaw/0"))? {
        js.extend(&fields, &[("rawArguments", raw.clone())])?;
    }
    if !js.nullish(reason) {
        js.extend(&fields, &[("reason", reason.clone())])?;
    }
    if !js.nullish(by) {
        js.extend(&fields, &[("by", by.clone())])?;
    }
    let retained = js.get_static(&owner, "retained")?;
    js.set_static(&retained, "length", &js.number(0.))?;
    js.set_static(&owner, "hookArgs", args)?;
    let registration = js.get_static(&host, "registration")?;
    let retain = bind_shared(js, "tool-retain", &retained, |js, [rows, v, _]| {
        let id = js.get_static(&rows, "length")?;
        js.call_static(&rows, "push", &[v])?;
        Ok(id)
    })?;
    let request = js.record_static(&[
        ("wave", wave.clone()),
        ("payload", fields),
        ("foreground", js.get_static(&call, "signal")?),
        ("background", js.get_static(&registration, "signal")?),
        ("retain", retain),
        (
            "completeBackground",
            js.get_static(&registration, "completeBackground")?,
        ),
    ])?;
    js.call_static(&owner, "fire", &[js.get_static(&registration, "callbacks")?, request])
}

fn parse<J: Js>(js: J, [owner, handle, _]: [J::Value; 3]) -> JsResult<J> {
    let retained = js.get_static(&owner, "retained")?;
    let result = (|| {
        let id = js.get_object_static(&owner, "hookArgs")?;
        let has = js.call_static(&live(js, "Object")?, "hasOwn", &[retained.clone(), handle.clone()])?;
        if !js.truthy(&has) || js.is_undefined(&id) {
            return Err(js.error("Error", missing("replacement")));
        }
        let cap = js.get_object_static(&owner, "cap")?;
        let args = js
            .call_static(&cap, "replace", &[id, at(js, &retained, &handle)?])
            .unwrap_or_else(|_| js.null());
        js.record_static(&[("kind", js.string("hookParsed")), ("args", args)])
    })();
    js.set_static(&owner, "hookArgs", &js.undefined())?;
    js.set_static(&retained, "length", &js.number(0.))?;
    js.array(&[result?])
}

// Validate a whole wave before invoking the first effect. Lifecycle
// callbacks have an immediate result and cannot share a mailbox batch.
pub(super) fn perform<J: Js>(js: J, [owner, actions, _]: [J::Value; 3]) -> JsResult<J> {
    let rows = js.elements(&actions)?;
    let mut work = Vec::with_capacity(rows.len());
    for action in &rows {
        let kind = js.text(&js.get_object_static(action, "kind")?).unwrap_or_default();
        let read = |key| js.get_object_static(action, key);
        if matches!(kind.as_str(), "hook" | "parseHook") {
            if rows.len() != 1 {
                return Err(js.error("TypeError", &kind));
            }
            if kind == "hook" {
                return hook(js, owner, &[read("wave")?, read("args")?, read("reason")?, read("by")?]);
            }
            return parse(js, [owner, read("handle")?, js.undefined()]);
        }
        work.push((kind, action));
    }
    for (kind, action) in work {
        let read = |key| js.get_object_static(action, key);
        let launch = || match kind.as_str() {
            "invoke" => invocation::start(js, &owner, action),
            "resolve" => resolve(js, owner.clone(), &[read("epoch")?, read("request")?, read("verdict")?]),
            "permission" | "notifyDenial" => {
                let name = if kind == "permission" { "permission" } else { "deny" };
                let task = js.call_static(&owner, name, std::slice::from_ref(action))?;
                js.call_static(&owner, "track", &[task])
            }
            "broker" => approval::broker(js, [owner.clone(), read("args")?, read("reason")?]),
            "awaitBroker" => approval::wait(js, [owner.clone(), js.undefined(), js.undefined()]),
            "invalidApproval" => js.call_static(&owner, "fatal", &[read("message")?, read("code")?]),
            _ => Err(js.error("TypeError", &kind)),
        };
        if let Err(error) = launch() {
            js.call_static(&owner, "failed", &[js.caught(error)?])?;
        }
    }
    js.call_static(&js.get_object_static(&owner, "mailbox")?, "take", &[])
}
