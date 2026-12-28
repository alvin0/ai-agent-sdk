//! Keep continuation addresses and invocation state reachable from escaped next callbacks.
use super::*;
use crate::js_glue::hook_decision;

fn enter<J: Js>(js: J, [state, updated, _]: [J::Value; 3]) -> JsResult<J> {
    let owner = js.get_object_static(&state, "owner")?;
    let effect = js.get_object_static(&state, "effect")?;
    let epoch = js.get_object_static(&effect, "epoch")?;
    let request = js.get_object_static(&owner, "nextRequest")?;
    js.set_static(
        &owner,
        "nextRequest",
        &js.number(js.numeric(&request).unwrap_or_default() + 1.),
    )?;
    let receipt = js.record_static(&[
        ("kind", js.string("enter")),
        ("epoch", epoch.clone()),
        ("invocation", js.get_object_static(&effect, "invocation")?),
        ("request", request.clone()),
    ])?;
    optional(js, &receipt, "updated", updated.clone())?;
    let data = js.array(&[owner, request, epoch, receipt, effect, updated])?;
    js.construct(
        &js.get_static(&js.global()?, "Promise")?,
        &[bind_shared(js, "policy-register", &data, register)?],
    )
}

fn next<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    js.call_static(&state, "enter", &[bind_shared(js, "tool-enter-policy", &state, enter)?])
}

/// Read the answer that decides the chain as each reader of it does.
fn decision<J: Js>(js: J, [owner, effect, value]: [&J::Value; 3]) -> JsResult<J> {
    let [review, asks, heard] = js.read_slots(effect, ["review", "asks", "heard"])?;
    if js.truthy(&asks) && hook_decision::says(js, value, "allow")? {
        return js.object();
    }
    let words = if js.truthy(&review) {
        hook_decision::REVIEW
    } else {
        hook_decision::TOOL
    };
    let (terms, word) = hook_decision::decide(js, value, words)?;
    if word == Some("ask") {
        js.set_static(owner, "asked", value)?;
        js.set_static(&terms, "kept", &js.boolean(true))?;
        let scope = js.get_static(&js.get_static(owner, "cap")?, "lifecycle")?;
        if !js.truthy(&heard) && !js.is_undefined(&scope) {
            // The scope of the lifecycle hooks reads the reason for nobody.
            reply::field(js, value, "reason")?;
        }
    }
    Ok(terms)
}

/// An outer hook gets the value itself, untouched. The engine gets the terms
/// of the answer that decides the chain.
fn verdict<J: Js>(js: J, [owner, effect, value]: [&J::Value; 3]) -> JsResult<J> {
    if js.truthy(&js.get_static(effect, "decides")?) {
        return match decision(js, [owner, effect, value]) {
            Ok(terms) => js.record_static(&[("kind", js.string("decision")), ("value", terms)]),
            Err(error) => reply::failure(js, owner, js.caught(error)?),
        };
    }
    let length = js.call_static(&js.get_static(owner, "verdicts")?, "push", std::slice::from_ref(value))?;
    let handle = js.number(js.numeric(&length).unwrap_or_default() - 1.);
    js.record_static(&[("kind", js.string("returned")), ("handle", handle)])
}

fn finish<J: Js>(js: J, state: &J::Value, failed: bool, value: J::Value) -> JsResult<J> {
    let owner = js.get_object_static(state, "owner")?;
    let effect = js.get_object_static(state, "effect")?;
    let request = js.get_object_static(&effect, "request")?;
    if js.truthy(&js.get_static(&owner, "closed")?) {
        js.call_static(state, "finish", &[js.undefined()])?;
        late_chain::settle(js, &owner, &request, &late_chain::outcome(js, failed, value)?)?;
        return Ok(js.undefined());
    }
    let waiter = js.call_static(&js.get_static(&owner, "waiting")?, "get", &[request])?;
    if !js.is_undefined(&waiter) {
        let outcome = late_chain::outcome(js, failed, value.clone())?;
        js.set_static(&waiter, "outcome", &outcome)?;
    }
    let verdict = if failed {
        reply::failure(js, &owner, value)?
    } else {
        verdict(js, [&owner, &effect, &value])?
    };
    let result = js.call_static(state, "finish", &[verdict])?;
    let receipt = js.record_static(&[
        ("kind", js.string("return")),
        ("epoch", js.get_object_static(&effect, "epoch")?),
        ("invocation", js.get_object_static(&effect, "invocation")?),
        ("verdict", js.get_object_static(&result, "verdict")?),
    ])?;
    optional(js, &receipt, "updated", js.get_object_static(&result, "updated")?)?;
    send(js, &owner, receipt)?;
    Ok(js.undefined())
}

/// What the chain needs of an effect after its packet is gone.
fn facts<J: Js>(js: J, effect: &J::Value, call: J::Value) -> JsResult<J> {
    let [epoch, invocation, decides] = js.read_slots(effect, ["epoch", "invocation", "decides"])?;
    let [policy, request, review] = js.read_slots(effect, ["policy", "request", "review"])?;
    let [asks, heard] = js.read_slots(effect, ["asks", "heard"])?;
    js.record_static(&[
        ("epoch", epoch),
        ("invocation", invocation),
        ("decides", decides),
        ("review", review),
        ("asks", asks),
        ("heard", heard),
        ("policy", policy),
        ("request", request),
        ("call", call),
    ])
}

pub(super) fn start<J: Js>(js: J, owner: &J::Value, effect: &J::Value) -> JsResult<J> {
    let callback = at(
        js,
        &js.get_object_static(owner, "policies")?,
        &js.get_object_static(effect, "policy")?,
    )?;
    let state = js.call_static(
        owner,
        "beforeState",
        &[callback.clone(), js.get_object_static(owner, "cap")?, effect.clone()],
    )?;
    let port = before::before(js, &state)?;
    // The invocation port is unique to this call and never exposed to the hook.
    js.set_static(&port, "owner", owner)?;
    let snapshot = facts(js, effect, js.get_object_static(&state, "call")?)?;
    js.set_static(&port, "effect", &snapshot)?;
    late_chain::begin(js, owner, js.get_object_static(effect, "request")?)?;
    let state = &port;
    let launch = || {
        let promise = live(js, "Promise")?;
        let resolve = js.get_static(&promise, "resolve")?;
        let hook = js.get_object_static(&port, "hook")?;
        let call = js.get_static(&hook, "call")?;
        let value = js
            .invoke(
                &call,
                &hook,
                &[
                    callback,
                    js.get_object_static(&port, "input")?,
                    js.call_static(owner, "wrap", &[bind_shared(js, "tool-policy-next", state, next)?])?,
                ],
            )
            // int32y run-tool-policy.ts:124
            .or_else(|e| js.member_failure(&call, "invocationPort.hook.call", e))?;
        let pending = js.invoke(&resolve, &promise, &[value])?;
        let done = js.call_static(
            &pending,
            "then",
            &[
                bind_shared(js, "tool-policy-fulfilled", state, |js, [s, v, _]| {
                    finish(js, &s, false, v)
                })?,
                bind_shared(js, "tool-policy-rejected", state, |js, [s, v, _]| {
                    finish(js, &s, true, v)
                })?,
            ],
        )?;
        js.call_static(owner, "watch", &[done])
    };
    launch().or_else(|e| finish(js, state, true, js.caught(e)?))
}

fn register<J: Js>(js: J, [data, resolve, reject]: [J::Value; 3]) -> JsResult<J> {
    let [owner, request, scope, receipt] = js.read_slots(&data, ["0", "1", "2", "3"])?;
    let [effect, updated] = js.read_slots(&data, ["4", "5"])?;
    let waiter = js.record_static(&[
        ("scope", scope),
        ("resolve", resolve),
        ("reject", reject),
        ("effect", effect),
        ("updated", updated),
    ])?;
    let row = [request.clone(), waiter.clone()];
    js.call_static(&js.get_static(&owner, "waiting")?, "set", &row)?;
    if js.truthy(&js.get_static(&owner, "closed")?) {
        late_chain::go_on(js, &owner, request, &waiter)?;
        return Ok(js.undefined());
    }
    send(js, &owner, receipt)
}

fn failed<J: Js>(js: J, [owner, error, _]: [J::Value; 3]) -> JsResult<J> {
    let mailbox = js.get_static(&owner, "mailbox")?;
    let post = js.get_static(&mailbox, "post")?;
    let receipt = reply::failure(js, &owner, error)?;
    js.invoke(&post, &mailbox, &[receipt])
}

fn track<J: Js>(js: J, [owner, task, _]: [J::Value; 3]) -> JsResult<J> {
    let pending = js.call_static(&task, "catch", &[js.get_static(&owner, "failed")?])?;
    js.call_static(&owner, "watch", &[pending])
}

fn fatal<J: Js>(js: J, [owner, message, code]: [J::Value; 3]) -> JsResult<J> {
    let error = js.call_static(&js.get_static(&owner, "ToolError")?, "fatal", &[message, code])?;
    failed(js, [owner, error, js.undefined()])
}

pub(super) fn setup<J: Js>(js: J, [owner, _, _]: [J::Value; 3]) -> JsResult<J> {
    let mailbox = js.construct(&js.get_static(&owner, "RunReadyMailbox")?, &[])?;
    let active = js.construct(&js.get_static(&js.global()?, "Set")?, &[])?;
    let watch = js.call_static(
        &js.get_static(&owner, "trackHost")?,
        "bind",
        &[js.undefined(), active.clone()],
    )?;
    for (key, value) in [
        ("mailbox", mailbox),
        ("active", active),
        ("watch", watch),
        ("waiting", js.construct(&js.get_static(&js.global()?, "Map")?, &[])?),
        ("nextRequest", js.number(0.0)),
        ("retained", js.array(&[])?),
        ("verdicts", js.array(&[])?),
        ("closed", js.undefined()),
        ("answer", js.undefined()),
        ("asked", js.undefined()),
        ("hookArgs", js.undefined()),
        ("failed", bind_shared(js, "policy-failed", &owner, failed)?),
        ("track", bind_shared(js, "policy-track", &owner, track)?),
        ("fatal", bind_shared(js, "policy-fatal", &owner, fatal)?),
    ] {
        js.set_static(&owner, key, &value)?;
    }
    Ok(owner)
}

pub(super) fn close<J: Js>(js: J, [owner, _, _]: [J::Value; 3]) -> JsResult<J> {
    let [mailbox, closed, active, answer] = js.read_slots(&owner, ["mailbox", "closed", "active", "answer"])?;
    if !js.truthy(&closed) {
        js.set_static(&owner, "closed", &js.boolean(true))?;
        js.call_static(&mailbox, "close", &[])?;
        late_chain::leave(js, &owner)?;
    }
    if !js.is_undefined(&answer) {
        // Nobody read this answer yet.
        js.call_static(&active, "add", &[answer])?;
    }
    if js.truthy(&js.opt_get_static(&active, "size")?) {
        return js.call_static(&live(js, "Promise")?, "allSettled", &[active]);
    }
    Ok(js.undefined())
}
