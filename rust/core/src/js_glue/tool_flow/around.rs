use super::*;

fn interrupted<J: Js>(js: J, work: &J::Value) -> JsResult<J, bool> {
    Ok(!js.is_undefined(work) && !js.is_undefined(&js.get_object_static(work, "reason")?))
}

pub(super) fn dispatch<J: Js>(js: J, [owner, action, work]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    if interrupted(js, &work)? {
        return Ok(js.undefined());
    }
    let get = |key| js.get_object_static(&action, key);
    let kind = js.text(&get("kind")?).unwrap_or_default();
    match kind.as_str() {
        "invoke" => {
            let callback = at(js, &js.get_object_static(&owner, "policies")?, &get("policy")?)?;
            let hook = js.opt_get(&callback, "around")?;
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
    let state = js.record_static(&[("owner", owner), ("slot", slot), ("invocation", invocation)])?;
    let promise = live(js, "Promise")?;
    js.construct(&promise, &[bind_shared(js, "around-register", &state, register)?])
}

fn register<J: Js>(js: J, [state, resolve, reject]: [J::Value; 3]) -> JsResult<J> {
    let [owner, slot, invocation] = js.read_slots(&state, ["owner", "slot", "invocation"])?;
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
    js.prefer_named_properties();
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

// A scheduler packet stays attached to the escaping next and promise
// callbacks. Do not make separate JS copies of slot and invocation, or
// bind native functions for the success and rejection paths.
fn launch<J: Js>(js: J, owner: &J::Value, action: &J::Value, hook: Option<(J::Value, J::Value)>) -> JsResult<J> {
    let (ready, subscribe, failed) = if hook.is_some() {
        ("callback", "awaitCallback", "callbackFailed")
    } else {
        ("body", "awaitBody", "bodyFailed")
    };
    let run = || {
        let output = match hook {
            Some((policy, method)) => js.call_static(owner, "invoke", &[action.clone(), policy, method])?,
            None => js.call_static(owner, "execute", std::slice::from_ref(action))?,
        };
        if !js.is_instance(&output, &live(js, "Promise")?)? {
            return js.call_static(owner, ready, &[action.clone(), output]);
        }
        js.call_static(owner, subscribe, &[action.clone(), output])
    };
    run().or_else(|error| js.call_static(owner, failed, &[action.clone(), js.caught(error)?]))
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
        js.set_static(&receipt, "failure", &fault)?;
    }
    send(
        js,
        &owner,
        js.record_static(&[("slot", js.get_object_static(state, "slot")?), ("receipt", receipt)])?,
    )
}

pub(super) fn watch<J: Js>(js: J, [state, timer, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    // Once a timer has been armed, every completion must check for
    // cancellation, including callbacks already in flight.
    let owner = js.get_object_static(&state, "owner")?;
    js.set_static(&owner, "post", &js.get_object_static(&owner, "postTimed")?)?;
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
