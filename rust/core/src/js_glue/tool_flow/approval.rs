use super::*;

/// The reason of the approval. The answer `ask` of a callback is read again for
/// each reader. An `ask` of a lifecycle hook has the fixed text `stated`.
pub(super) fn reason<J: Js>(js: J, owner: &J::Value, stated: J::Value) -> JsResult<J> {
    let asked = js.get_static(owner, "asked")?;
    if js.is_undefined(&asked) {
        return Ok(if js.nullish(&stated) { js.undefined() } else { stated });
    }
    reply::field(js, &asked, "reason")
}

/// The text for the model when nobody approved the call.
fn refusal<J: Js>(js: J, owner: &J::Value, receipt: &J::Value) -> JsResult<J, ()> {
    let reason = reason(js, owner, js.undefined())?;
    if !js.nullish(&reason) && js.type_of(&reason) != Type::String {
        return Err(js.error("TypeError", "the reason of a tool decision must be a string"));
    }
    optional(js, receipt, "reason", reason)
}

/// No approver is configured.
pub(super) fn explain<J: Js>(js: J, owner: &J::Value) -> JsResult<J> {
    let receipt = named(js, "explained")?;
    refusal(js, owner, &receipt)?;
    send(js, owner, receipt)
}

fn answered<J: Js>(js: J, [owner, answer, _]: [J::Value; 3]) -> JsResult<J> {
    let receipt = js.call_static(&owner, "brokerReceipt", std::slice::from_ref(&answer))?;
    if js.text(&answer).as_deref() == Some("deny") {
        refusal(js, &owner, &receipt)?;
    }
    Ok(receipt)
}

pub(super) fn broker<J: Js>(js: J, [owner, args, stated]: [J::Value; 3]) -> JsResult<J> {
    let cap = js.get_static(&owner, "cap")?;
    let approve = if js.is_undefined(&js.get_static(&owner, "answer")?) {
        js.get_static(&cap, "approve")?
    } else {
        js.undefined()
    };
    if js.is_undefined(&approve) {
        return Err(js.error("Error", missing("broker")));
    }
    // int32y run-tool-policy.ts:91
    let method = js.get_static(&approve, "call")?;
    let call = js.call_static(&cap, "context", &[args])?;
    let mut shown = reason(js, &owner, stated.clone())?;
    if !js.is_undefined(&shown) {
        shown = reason(js, &owner, stated)?;
    }
    let approval = js
        .invoke(&method, &approve, &[cap, call, shown])
        .or_else(|e| js.member_failure(&method, "approve.call", e))?;
    let request = js.get_static(&approval, "request")?;
    let pending = promise(js, js.get_static(&approval, "pending")?)?;
    let mapped = js.call_static(
        &pending,
        "then",
        &[bind_shared(js, "tool-broker-answer", &owner, answered)?],
    )?;
    let failure = bind_shared(js, "tool-broker-failure", &owner, |js, [s, error, _]| {
        reply::failure(js, &s, error)
    })?;
    let answer = js.call_static(&mapped, "catch", &[failure])?;
    js.set_static(&owner, "answer", &answer)?;
    js.call_static(&owner, "watch", &[answer])?;
    send(
        js,
        &owner,
        js.record_static(&[("kind", js.string("brokerStarted")), ("request", request)])?,
    )
}

pub(super) fn wait<J: Js>(js: J, [owner, _, _]: [J::Value; 3]) -> JsResult<J> {
    let pending = js.get_static(&owner, "answer")?;
    if js.is_undefined(&pending) {
        return Err(js.error("Error", missing("pending")));
    }
    js.set_static(&owner, "answer", &js.undefined())?;
    let post = bind_shared(js, "tool-post", &owner, |js, [s, receipt, _]| send(js, &s, receipt))?;
    js.call_static(&pending, "then", &[post])?;
    Ok(js.undefined())
}

pub(super) fn permission<J: Js>(js: J, [owner, args, answer]: [J::Value; 3]) -> JsResult<J> {
    let output = js.object()?;
    if matches(js, &answer, "decision", "deny")? {
        js.set_static(&output, "decision", &js.string("deny"))?;
        optional(js, &output, "reason", js.get_static(&answer, "reason")?)?;
        optional(js, &output, "by", js.get_static(&answer, "by")?)?;
    } else if matches(js, &answer, "decision", "abort")? {
        js.set_static(&output, "decision", &js.string("abort"))?;
        optional(js, &output, "reason", js.get_static(&answer, "reason")?)?;
    } else {
        let mut updated = None;
        if !js.is_undefined(&js.get_static(&answer, "updatedArgs")?) {
            let replacement = js.get_static(&answer, "updatedArgs")?;
            let Ok(id) = js.call_static(&js.get_static(&owner, "cap")?, "replace", &[args, replacement]) else {
                return send(js, &owner, named(js, label("/callbacks/replacementVerdict/kind"))?);
            };
            updated = Some(id).filter(|id| !js.is_undefined(id));
        }
        if let Some(id) = updated {
            // The review of the new arguments comes first. Then the engine
            // asks if the answer still allows the call.
            js.set_static(&owner, "replacing", &answer)?;
            js.extend(&output, &[("updatedArgs", id), ("deferred", js.boolean(true))])?;
        } else if matches(js, &answer, "decision", "allow")? {
            js.set_static(&output, "decision", &js.string("allow"))?;
        }
    }
    send(
        js,
        &owner,
        js.record_static(&[("kind", js.string("permission")), ("answer", output)])?,
    )
}

/// The new arguments passed their review. Read the decision about the call.
pub(super) fn confirm<J: Js>(js: J, owner: &J::Value) -> JsResult<J> {
    let answer = js.get_static(owner, "replacing")?;
    js.set_static(owner, "replacing", &js.undefined())?;
    let output = js.object()?;
    if matches(js, &answer, "decision", "allow")? {
        js.set_static(&output, "decision", &js.string("allow"))?;
    }
    let receipt = js.record_static(&[("kind", js.string("permission")), ("answer", output)])?;
    send(js, owner, receipt)
}

pub(super) fn receipt<J: Js>(js: J, [answer, _, _]: [J::Value; 3]) -> JsResult<J> {
    let answer = if js.type_of(&answer) == Type::String {
        answer
    } else {
        js.string("")
    };
    js.record_static(&[("kind", js.string("broker")), ("answer", answer)])
}

// These run inside the host's async functions. A missing callback therefore
// rejects that operation rather than throwing out of the policy dispatcher.
pub(super) fn request<J: Js>(js: J, [owner, effect, _]: [J::Value; 3]) -> JsResult<J> {
    let policies = js.get_object_static(&owner, "policies")?;
    let policy = at(js, &policies, &js.get_object_static(&effect, "policy")?)?;
    let handler = js.opt_get_static(&policy, "permission")?;
    if js.is_undefined(&handler) {
        return Err(js.error("Error", missing("permission")));
    }
    let cap = js.get_object_static(&owner, "cap")?;
    let call = js.call_static(&cap, "context", &[js.get_object_static(&effect, "args")?])?;
    let reason = reason(js, &owner, js.get_object_static(&effect, "reason")?)?;
    // int32y run-tool-policy.ts:152
    js.call_labeled(&handler, ("call", "handler.call"), &[policy, call, reason])
}

pub(super) fn denied<J: Js>(js: J, [policy, call, effect]: [J::Value; 3]) -> JsResult<J> {
    let handler = js.opt_get_static(&policy, "denied")?;
    if js.is_undefined(&handler) {
        return Err(js.error("Error", missing("denied")));
    }
    // int32y run-tool-policy.ts:160
    js.call_labeled(
        &handler,
        ("call", "bound(...).call"),
        &[
            policy,
            call,
            js.get_object_static(&effect, "reason")?,
            js.get_object_static(&effect, "by")?,
        ],
    )
}

// The async adapter awaits exactly one callback at a time. Keep the live
// iterator so changes during the await are visible on the next advance.
pub(super) fn deny<J: Js>(js: J, [owner, effect, _]: [J::Value; 3]) -> JsResult<J> {
    let cap = js.get_object_static(&owner, "cap")?;
    let context = js.call_static(&cap, "context", &[js.get_object_static(&effect, "args")?])?;
    let indexes = js.get_object_static(&effect, "policies")?;
    let method = js.call_static(
        &js.global_value("Reflect")?,
        "get",
        &[indexes.clone(), js.iterator_key(false)?],
    )?;
    let iter = js.invoke(&method, &indexes, &[])?;
    let state = js.record_static(&[
        ("owner", owner),
        ("effect", effect),
        ("context", context),
        ("next", js.get_static(&iter, "next")?),
        ("iter", iter),
    ])?;
    bind_shared(js, "tool-deny-advance", &state, advance)
}

fn advance<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let owner = js.get_object_static(&state, "owner")?;
    let step = js.invoke(
        &js.get_object_static(&state, "next")?,
        &js.get_object_static(&state, "iter")?,
        &[],
    )?;
    if js.truthy(&js.get_object_static(&step, "done")?) {
        send(js, &owner, named(js, "denied")?)?;
        return Ok(js.undefined());
    }
    let policy = at(
        js,
        &js.get_object_static(&owner, "policies")?,
        &js.get_object_static(&step, "value")?,
    )?;
    let pending = denied(
        js,
        [
            policy,
            js.get_object_static(&state, "context")?,
            js.get_object_static(&state, "effect")?,
        ],
    )?;
    js.record_static(&[("pending", pending)])
}
