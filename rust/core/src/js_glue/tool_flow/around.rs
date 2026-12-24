use super::*;

fn interrupted<J: Js>(js: J, work: &J::Value) -> JsResult<J, bool> {
    Ok(!js.is_undefined(work) && !js.is_undefined(&js.get_object_static(work, "reason")?))
}

pub(super) fn dispatch<J: Js>(js: J, [owner, action, work]: [J::Value; 3]) -> JsResult<J> {
    if interrupted(js, &work)? {
        return Ok(js.undefined());
    }
    let get = |key| js.get_object_static(&action, key);
    let kind = js.text(&get("kind")?).unwrap_or_default();
    match kind.as_str() {
        "invoke" => {
            let callback = at(js, &js.get_object_static(&owner, "policies")?, &get("policy")?)?;
            let hook = js.opt_get_static(&callback, "around")?;
            if js.is_undefined(&hook) {
                return Err(js.error("Error", missing("around")));
            }
            launch(js, &owner, &action, Some((callback, hook)))
        }
        "execute" => launch(js, &owner, &action, None),
        "resolve" => {
            let pending = take(js, &owner, get("request")?, get("slot")?)?;
            let value = get("value")?;
            if matches(js, &value, "kind", label("/callbacks/outcome/result"))? {
                let result = review::continuation(js, js.get_object_static(&value, "result")?)?;
                js.call_static(&pending, "resolve", &[result])
            } else {
                reject(js, &owner, &pending, &value)
            }
        }
        _ => Err(js.error("TypeError", &kind)),
    }
}

// next() can reenter immediately or escape the callback. Check the current
// owner and timer before allocating the caller's promise and request.
pub(super) fn next<J: Js>(js: J, [owner, action, work]: [J::Value; 3]) -> JsResult<J> {
    let closed = js.get_object_static(&owner, "closed")?;
    if !js.is_undefined(&closed) || interrupted(js, &work)? {
        let source = if js.is_undefined(&closed) { work } else { closed };
        return js.call_static(
            &live(js, "Promise")?,
            "reject",
            &[js.get_object_static(&source, "reason")?],
        );
    }
    let [slot, invocation] = js.read_slots(&action, ["slot", "invocation"])?;
    let state = js.array(&[owner, slot, invocation])?;
    let promise = live(js, "Promise")?;
    js.construct(&promise, &[bind_shared(js, "around-register", &state, register)?])
}

fn register<J: Js>(js: J, [state, resolve, reject]: [J::Value; 3]) -> JsResult<J> {
    let [owner, slot, invocation] = js.read_slots(&state, ["0", "1", "2"])?;
    let request = js.get_static(&owner, "nextRequest")?;
    js.set_static(
        &owner,
        "nextRequest",
        &js.number(js.numeric(&request).unwrap_or_default() + 1.),
    )?;
    let request = reserve(js, [request, js.undefined(), js.undefined()])?;
    let waiter = js.record_static(&[("scope", slot.clone()), ("resolve", resolve), ("reject", reject)])?;
    js.call_static(&js.get_static(&owner, "waiting")?, "set", &[request.clone(), waiter])?;
    let receipt = js.record_static(&[
        ("kind", js.string("next")),
        ("invocation", invocation),
        ("request", request),
    ])?;
    send(js, &owner, js.record_static(&[("slot", slot), ("receipt", receipt)])?)
}

pub(super) fn reserve<J: Js>(js: J, [request, _, _]: [J::Value; 3]) -> JsResult<J> {
    if js.numeric(&request).is_some_and(|id| {
        id > CONTRACT
            .get("limit")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or_default()
    }) {
        return Err(js.error("Error", missing("request")));
    }
    Ok(request)
}

pub(super) fn post<J: Js>(js: J, [owner, row, work]: [J::Value; 3]) -> JsResult<J> {
    if interrupted(js, &work)? {
        return Ok(js.undefined());
    }
    if !js.is_undefined(&work) {
        let receipt = js.get_object_static(&row, "receipt")?;
        if js.equal(
            &js.get_object_static(&work, "root")?,
            &js.get_object_static(&receipt, "invocation")?,
        ) {
            js.call_static(&work, "cancel", &[])?;
            js.call_static(
                &js.get_object_static(&owner, "timed")?,
                "delete",
                &[js.get_object_static(&row, "slot")?],
            )?;
        }
    }
    send(js, &owner, row)
}

// The action stays live until settlement. In particular, a timer can be
// armed after launch but before either callback posts its receipt.
fn settle<J: Js>(js: J, state: &J::Value, value: J::Value, failed: bool) -> JsResult<J> {
    let [owner, action, hook] = js.read_slots(state, ["0", "1", "2"])?;
    let hook = js.truthy(&hook);
    let fields = || js.read_slots(&action, ["slot", "invocation"]);
    let early = if hook { Some(fields()?) } else { None };
    let threw = |cause| {
        let cap = js.get_static(&owner, "cap")?;
        let fault = if hook {
            reply::hook_fault(js, &cap, cause)?
        } else {
            js.call_static(&cap, "fault", &[cause])?
        };
        reply::relabel(js, &fault, "threw")
    };
    let outcome = if failed {
        threw(value)?
    } else if !hook {
        value
    } else if let Err(error) = reply::result(js, &js.get_static(&owner, "host")?, &value) {
        threw(js.caught(error)?)?
    } else {
        js.record_static(&[("kind", js.string("returned")), ("result", value)])?
    };
    let [slot, invocation] = match early {
        Some(fields) => fields,
        None => fields()?,
    };
    let (kind, key) = if hook {
        ("callback", "value")
    } else {
        ("body", "outcome")
    };
    let receipt = js.record_static(&[("kind", js.string(kind)), ("invocation", invocation), (key, outcome)])?;
    let row = js.record_static(&[("slot", slot.clone()), ("receipt", receipt)])?;
    let work = js.call_static(&js.get_static(&owner, "timed")?, "get", &[slot])?;
    post(js, [owner, row, work])
}

fn launch<J: Js>(js: J, owner: &J::Value, action: &J::Value, hook: Option<(J::Value, J::Value)>) -> JsResult<J> {
    // A private tuple remains reachable only through the settlement callbacks.
    let state = js.array(&[owner.clone(), action.clone(), js.boolean(hook.is_some())])?;
    let run = || {
        let output = match hook {
            Some((policy, method)) => invoke_hook(js, owner, action, (policy, method))?,
            None => {
                let cap = js.get_static(owner, "cap")?;
                let execute = js.get_static(&cap, "execute")?;
                js.invoke(&execute, &cap, &[js.get_static(action, "args")?])
                    .or_else(|err| js.member_failure(&execute, "capability.execute", err))?
            }
        };
        if !js.is_instance(&output, &live(js, "Promise")?)? {
            return settle(js, &state, output, false);
        }
        let pending = js.call_static(
            &output,
            "then",
            &[
                bind_shared(js, "around-success", &state, |js, [state, value, _]| {
                    settle(js, &state, value, false)
                })?,
                bind_shared(js, "around-failure", &state, |js, [state, error, _]| {
                    settle(js, &state, error, true)
                })?,
            ],
        )?;
        let timed = js.get_static(owner, "timed")?;
        let get = js.get_static(&timed, "get")?;
        let work = js.invoke(&get, &timed, &[js.get_static(action, "slot")?])?;
        js.call_static(owner, "trackHost", &[js.opt_get_static(&work, "pending")?, pending])
    };
    run().or_else(|error| settle(js, &state, js.caught(error)?, true))
}

fn stop<J: Js>(js: J, [state, reason, _]: [J::Value; 3]) -> JsResult<J> {
    let work = js.get_object_static(&state, "work")?;
    js.set_static(&work, "reason", &reason)?;
    let owner = js.get_object_static(&state, "owner")?;
    let waiting = js.get_object_static(&owner, "waiting")?;
    let slot = js.get_object_static(&state, "slot")?;
    crate::js_glue::iterable::for_each(js, &waiting, |entry| {
        let waiter = js.get_object_static(&entry, "1")?;
        if js.equal(&js.get_object_static(&waiter, "scope")?, &slot) {
            js.call_static(&waiting, "delete", &[js.get_object_static(&entry, "0")?])?;
            js.call_static(&waiter, "reject", std::slice::from_ref(&reason))?;
        }
        Ok(())
    })?;
    let pending = js.get_object_static(&work, "pending")?;
    if js.numeric(&js.get_object_static(&pending, "size")?) == Some(0.) {
        return Ok(js.undefined());
    }
    js.call_static(&live(js, "Promise")?, "allSettled", &[pending])
}

fn expired<J: Js>(js: J, state: &J::Value, failure: Option<J::Value>) -> JsResult<J> {
    let owner = js.get_object_static(state, "owner")?;
    let receipt = named(js, "pipelineExpired")?;
    if let Some(error) = failure {
        let fault = js.call_static(&js.get_object_static(&owner, "cap")?, "fault", &[error])?;
        js.set_static(&receipt, "failure", &reply::thrown(js, &fault)?)?;
    }
    send(
        js,
        &owner,
        js.record_static(&[("slot", js.get_object_static(state, "slot")?), ("receipt", receipt)])?,
    )
}

pub(super) fn watch<J: Js>(js: J, [owner, state, timer]: [J::Value; 3]) -> JsResult<J> {
    let work = js.record_static(&[
        ("root", js.get_static(&state, "root")?),
        ("pending", js.new_instance("Set", &[])?),
        ("cancel", js.get_static(&owner, "noop")?),
    ])?;
    js.call_static(
        &js.get_static(&owner, "timed")?,
        "set",
        &[js.get_static(&state, "slot")?, work.clone()],
    )?;
    js.write_slot(&state, "work", &work)?;
    js.write_slot(&state, "owner", &owner)?;
    let cancel = js.call_static(
        &timer,
        "watch",
        &[
            bind_shared(js, "tool-around-stop", &state, stop)?,
            bind_shared(js, "tool-expired", &state, |js, [s, _, _]| expired(js, &s, None))?,
            bind_shared(js, "tool-expired-error", &state, |js, [s, e, _]| {
                expired(js, &s, Some(e))
            })?,
        ],
    )?;
    js.set_static(&js.get_object_static(&state, "work")?, "cancel", &cancel)?;
    Ok(js.undefined())
}

// run-tool-around.ts:32-38. Read both callees before producing the context.
// The host supplies an ordinary, constructible next() retaining the action.
fn invoke_hook<J: Js>(js: J, owner: &J::Value, action: &J::Value, (policy, hook): (J::Value, J::Value)) -> JsResult<J> {
    let promise = live(js, "Promise")?;
    let resolve = js.get_static(&promise, "resolve")?;
    let method = js.get_static(&hook, "call")?;
    let cap = js.get_object_static(owner, "cap")?;
    let context = js.get_static(&cap, "context")?;
    let input = js
        .invoke(&context, &cap, &[js.get_static(action, "args")?])
        .or_else(|err| js.member_failure(&context, "capability.context", err))?;
    let next = js.call_static(owner, "continuation", std::slice::from_ref(action))?;
    let result = js
        .invoke(&method, &hook, &[policy, input, next])
        .or_else(|err| js.member_failure(&method, "hook.call", err))?;
    js.invoke(&resolve, &promise, &[result])
}
