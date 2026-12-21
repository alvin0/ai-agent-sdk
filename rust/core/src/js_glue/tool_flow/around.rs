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
    js.call_static(&owner, "open", &[action])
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

fn timer<J: Js>(js: J, owner: &J::Value, slot: &J::Value) -> JsResult<J> {
    js.call_static(
        &js.get_object_static(owner, "timed")?,
        "get",
        std::slice::from_ref(slot),
    )
}

fn finish<J: Js>(js: J, state: &J::Value, value: J::Value, failed: bool) -> JsResult<J> {
    let owner = js.get_object_static(state, "owner")?;
    let callback = js.truthy(&js.get_object_static(state, "callback")?);
    let slot = js.get_object_static(state, "slot")?;
    let outcome = if failed {
        let fault = js.call_static(&js.get_object_static(&owner, "cap")?, "fault", &[value])?;
        let result = named(js, label("/callbacks/outcome/fault"))?;
        js.spread(&result, fault)?;
        result
    } else if callback {
        js.record_static(&[
            ("kind", js.string(label("/callbacks/outcome/result"))),
            ("result", value),
        ])?
    } else {
        value
    };
    let receipt = js.record_static(&[
        ("kind", js.string(if callback { "callback" } else { "body" })),
        ("invocation", js.get_object_static(state, "invocation")?),
        (if callback { "value" } else { "outcome" }, outcome),
    ])?;
    let row = js.record_static(&[("slot", slot.clone()), ("receipt", receipt)])?;
    let work = timer(js, &owner, &slot)?;
    post(js, [owner, row, work])?;
    Ok(js.undefined())
}

fn advance<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let owner = js.get_object_static(&state, "owner")?;
    let work = timer(js, &owner, &js.get_object_static(&state, "slot")?)?;
    next(js, [owner, js.get_object_static(&state, "action")?, work])
}

// Fetch resolve before entering the hook. A synchronous hook can replace
// Promise.resolve or reenter next() before we see the returned thenable.
fn launch<J: Js>(js: J, owner: &J::Value, action: &J::Value, hook: Option<(J::Value, J::Value)>) -> JsResult<J> {
    let slot = js.get_object_static(action, "slot")?;
    let state = js.record_static(&[
        ("owner", owner.clone()),
        ("action", action.clone()),
        ("callback", js.boolean(hook.is_some())),
        ("slot", slot.clone()),
        ("invocation", js.get_object_static(action, "invocation")?),
    ])?;
    let args = js.get_object_static(action, "args")?;
    let cap = js.get_object_static(owner, "cap")?;
    let run = || {
        let output = if let Some((policy, method)) = hook {
            let promise = live(js, "Promise")?;
            let resolve = js.get_static(&promise, "resolve")?;
            let call = js.get_static(&method, "call")?;
            let context = js.call_static(&cap, "context", &[args])?;
            let next = bind_shared(js, "tool-around-next", &state, advance)?;
            let next = js.call_static(owner, "wrap", &[next])?;
            let result = js
                .invoke(&call, &method, &[policy, context, next])
                .or_else(|e| js.member_failure(&call, "call", e))?;
            js.invoke(&resolve, &promise, &[result])?
        } else {
            js.call_static(&cap, "execute", &[args])?
        };
        if !js.is_instance(&output, &live(js, "Promise")?)? {
            return finish(js, &state, output, false);
        }
        let pending = js.call_static(
            &output,
            "then",
            &[
                bind_shared(js, "tool-around-success", &state, |js, [s, v, _]| {
                    finish(js, &s, v, false)
                })?,
                bind_shared(js, "tool-around-failure", &state, |js, [s, v, _]| {
                    finish(js, &s, v, true)
                })?,
            ],
        )?;
        let work = timer(js, owner, &slot)?;
        if !js.is_undefined(&work) {
            js.call_static(owner, "track", &[js.get_object_static(&work, "pending")?, pending])?;
        }
        Ok(js.undefined())
    };
    run().or_else(|error| finish(js, &state, js.caught(error)?, true))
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
