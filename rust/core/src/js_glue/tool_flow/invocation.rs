//! Keep continuation addresses and invocation state reachable from escaped next callbacks.
use super::*;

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
    optional(js, &receipt, "updated", updated)?;
    js.call_static(&owner, "open", &[request, epoch, receipt])
}

fn next<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let port = js.get_object_static(&state, "port")?;
    js.call_static(&port, "enter", &[bind_shared(js, "tool-enter-policy", &state, enter)?])
}

fn finish<J: Js>(js: J, state: &J::Value, failed: bool, value: J::Value) -> JsResult<J> {
    let owner = js.get_object_static(state, "owner")?;
    let effect = js.get_object_static(state, "effect")?;
    let verdict = if failed {
        js.record_static(&[("kind", js.string("failure")), ("error", error_id(js, &owner, value)?)])?
    } else {
        js.record_static(&[("kind", js.string("decision")), ("value", value)])?
    };
    let result = js.call_static(&js.get_object_static(state, "port")?, "finish", &[verdict])?;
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

pub(super) fn start<J: Js>(js: J, owner: &J::Value, effect: &J::Value) -> JsResult<J> {
    let callback = at(
        js,
        &js.get_object_static(owner, "policies")?,
        &js.get_object_static(effect, "policy")?,
    )?;
    let port = js.call_static(
        owner,
        "before",
        &[callback.clone(), js.get_object_static(owner, "cap")?, effect.clone()],
    )?;
    let state = js.record_static(&[
        ("owner", owner.clone()),
        ("effect", effect.clone()),
        ("port", port.clone()),
    ])?;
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
                    js.call_static(owner, "wrap", &[bind_shared(js, "tool-policy-next", &state, next)?])?,
                ],
            )
            .or_else(|e| js.member_failure(&call, "call", e))?;
        let pending = js.invoke(&resolve, &promise, &[value])?;
        let done = js.call_static(
            &pending,
            "then",
            &[
                bind_shared(js, "tool-policy-fulfilled", &state, |js, [s, v, _]| {
                    finish(js, &s, false, v)
                })?,
                bind_shared(js, "tool-policy-rejected", &state, |js, [s, v, _]| {
                    finish(js, &s, true, v)
                })?,
            ],
        )?;
        js.call_static(owner, "watch", &[done])
    };
    launch().or_else(|e| finish(js, &state, true, js.caught(e)?))
}
