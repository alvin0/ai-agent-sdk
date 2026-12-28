use super::*;
fn resolve<J: Js>(js: J, owner: J::Value, values: &[J::Value]) -> JsResult<J> {
    let [epoch, request, verdict] = values else {
        return Err(js.error("TypeError", "resolve"));
    };
    let pending = take(js, &owner, request.clone(), epoch.clone())?;
    if matches(js, verdict, "kind", "failure")? {
        return reject(js, &owner, &pending, verdict);
    }
    let value = if matches(js, verdict, "kind", "returned")? {
        let handle = js.get_static(verdict, "handle")?;
        at(js, &js.get_static(&owner, "verdicts")?, &handle)?
    } else if matches(js, verdict, "kind", "decision")? {
        js.get_static(verdict, "value")?
    } else {
        before::invalid(js)?
    };
    js.call_static(&pending, "resolve", &[value])
}

fn tool_facts<J: Js>(js: J, fields: &J::Value, call: &J::Value) -> JsResult<J, ()> {
    for (field, fact) in [("toolCallId", "callId"), ("toolName", "toolName"), ("args", "args")] {
        js.extend(fields, &[(field, js.get_static(call, fact)?)])?;
    }
    optional(js, fields, "parentCallId", js.get_static(call, "parentCallId")?)
}

fn hook_fields<J: Js>(js: J, [owner, action, fields, call]: [&J::Value; 4], event: &str) -> JsResult<J, ()> {
    let read = |key| js.get_object_static(action, key);
    let notice = read("notice")?;
    if js.nullish(&notice) {
        tool_facts(js, fields, call)?;
        if event == label("/payloadRaw/0") {
            js.extend(fields, &[("rawArguments", js.get_static(call, "rawArguments")?)])?;
        }
        for name in ["reason", "by"] {
            let value = read(name)?;
            // A callback can give `null` as its reason. The hook gets it as it is.
            let live = name == "reason" && event == "PermissionRequest";
            let value = if live {
                approval::reason(js, owner, value)?
            } else {
                value
            };
            if !js.is_undefined(&value) && (live || !js.nullish(&value)) {
                js.extend(fields, &[(name, value)])?;
            }
        }
    } else {
        for name in ["notificationType", "message"] {
            js.extend(fields, &[(name, js.get_static(&notice, name)?)])?;
        }
    }
    Ok(())
}

fn hook<J: Js>(js: J, owner: J::Value, action: &J::Value) -> JsResult<J> {
    let read = |key| js.get_object_static(action, key);
    let (wave, args) = (read("wave")?, read("args")?);
    let cap = js.get_static(&owner, "cap")?;
    let host = js.get_static(&cap, "lifecycle")?;
    if js.is_undefined(&host) {
        return Err(js.error("Error", missing("hook")));
    }
    let call = js.call_static(&cap, "context", std::slice::from_ref(&args))?;
    let fields = js.record_static(&[
        ("turn", js.get_static(&call, "turn")?),
        ("step", js.get_static(&call, "step")?),
    ])?;
    optional(js, &fields, "runId", js.get_static(&host, "runId")?)?;
    optional(js, &fields, "conversationId", js.get_static(&host, "conversationId")?)?;
    let event = js.text(&js.get_static(&wave, "event")?).unwrap_or_default();
    hook_fields(js, [&owner, action, &fields, &call], &event)?;
    let retained = js.get_static(&owner, "retained")?;
    js.set_static(&retained, "length", &js.number(0.))?;
    js.set_static(&owner, "hookArgs", &args)?;
    let registration = js.get_static(&host, "registration")?;
    let retain = bind_shared(js, "tool-retain", &retained, |js, [rows, v, _]| {
        let id = js.get_static(&rows, "length")?;
        js.call_static(&rows, "push", &[v])?;
        Ok(id)
    })?;
    let request = js.record_static(&[
        ("wave", wave),
        ("payload", fields),
        ("foreground", js.get_static(&call, "signal")?),
        ("background", js.get_static(&registration, "signal")?),
        ("retain", retain),
        (
            "completeBackground",
            js.get_static(&registration, "completeBackground")?,
        ),
    ])?;
    let reply = js.call_static(&owner, "fire", &[js.get_static(&registration, "callbacks")?, request])?;
    if event != "PermissionRequest" {
        return Ok(reply);
    }
    // The reader hears the pending call between the permission hook and the broker.
    let task = js.call_static(&js.global_value("Promise")?, "resolve", &[reply])?;
    js.call_static(&js.call_static(&task, "then", &[])?, "then", &[])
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
                return hook(js, owner, action);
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
            "confirmPermission" => approval::confirm(js, &owner),
            "explain" => approval::explain(js, &owner),
            "awaitBroker" => approval::wait(js, [owner.clone(), js.undefined(), js.undefined()]),
            "fatal" => js.call_static(&owner, "fatal", &[read("message")?, read("code")?]),
            _ => Err(js.error("TypeError", &kind)),
        };
        if let Err(error) = launch() {
            js.call_static(&owner, "failed", &[js.caught(error)?])?;
        }
    }
    js.call_static(&js.get_object_static(&owner, "mailbox")?, "take", &[])
}
