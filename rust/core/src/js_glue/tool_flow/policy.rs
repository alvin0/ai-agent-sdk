use super::*;

fn hook<J: Js>(js: J, owner: J::Value, action: &J::Value) -> JsResult<J> {
    let event = js.get_static(&js.get_static(action, "wave")?, "event")?;
    let permission = js.equal(&event, &js.string("PermissionRequest"));
    let raw = js.equal(&event, &js.string(label("/payloadRaw/0")));
    let reply = js.call_static(
        &owner,
        "fire",
        &[action.clone(), js.boolean(raw), js.boolean(permission)],
    )?;
    if !permission {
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
