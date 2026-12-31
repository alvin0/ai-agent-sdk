mod response;
pub(in crate::js_glue) use response::failure as response_failure;
pub(in crate::js_glue) use response::record_wake;

use super::{Js, JsResult, team_wake_state::Wake};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    match method.as_str() {
        "teamMemberView" => member_view(js, &first),
        "responseText" => response::text(js, &first),
        "responseStructured" => response::structured(js, &first),
        "responseFailure" => response::failure(js, &first),
        "teamToolAccess" => access(js, &first),
        "localMemberIdle" => idle(js, &first, second),
        "teamTimeouts" => timeouts(js, &hooks, &first, second),
        "routingGuidance" => routing(js, &first, &second),
        "recordAnsweredWake" => response::answered(js, &first),
        "recordWakeResponse" => response::record_wake(js, &first, &second),
        "answeredWake" => {
            let answered = js.opt_call(&js.get(&first, "session")?, "hasUnansweredInput", &[])?;
            Ok(js.boolean(js.equal(&answered, &js.boolean(false))))
        }
        "waitToolSchema" => wait_schema(js, &first, second),
        _ => Err(js.error("TypeError", "Unknown team support command")),
    }
}

pub(super) fn member_view<J: Js>(js: J, member: &J::Value) -> JsResult<J> {
    let remote = js.equal(&js.get_static(member, "kind")?, &js.string("remote"));
    let name = js.get_static(member, "name")?;
    let receiver = js.get_static(member, if remote { "transport" } else { "session" })?;
    let (agent, conversation) = if remote {
        (js.get_static(&receiver, "agentId")?, None)
    } else {
        let id = js.get_static(&js.get_static(&receiver, "definition")?, "id")?;
        (id, Some(js.get_static(&receiver, "conversationId")?))
    };
    let mut fields = vec![
        ("name", name),
        ("agentId", agent),
        ("kind", js.string(if remote { "remote" } else { "local" })),
    ];
    if let Some(conversation) = conversation {
        fields.push(("conversationId", conversation));
    }
    fields.push(("role", js.get_static(member, "role")?));
    fields.push(("status", js.string(status(js, member, remote)?)));
    let protocol = if remote {
        js.get_static(&receiver, "protocol")?
    } else {
        js.string("in-process")
    };
    fields.push(("protocol", protocol));
    let deliveries = if remote {
        js.array(&[js.string("wakeup")])?
    } else {
        js.array(&[js.string("quiet"), js.string("wakeup")])?
    };
    let object = js.global_value("Object")?;
    fields.push(("deliveries", js.call_static(&object, "freeze", &[deliveries])?));
    for name in ["description", "error", "outcome"] {
        let value = js.get_static(member, name)?;
        if !js.is_undefined(&value) {
            fields.push((name, value));
        }
    }
    js.call_static(&object, "freeze", &[js.record_static(&fields)?])
}

fn status<J: Js>(js: J, member: &J::Value, remote: bool) -> JsResult<J, &'static str> {
    use crate::team::member_support::member_status;
    if !js.is_undefined(&js.get(member, "error")?) {
        return Ok(member_status(true, false, false));
    }
    if remote {
        let pending = js.global_call("Number", &[js.get(member, "pending")?])?;
        return Ok(member_status(
            false,
            false,
            js.numeric(&pending).unwrap_or_default() > 0.0,
        ));
    }
    if !js.is_undefined(&js.get(member, "pendingStart")?) {
        return Ok(member_status(false, true, false));
    }
    let running = js.truthy(&js.get(&js.get(member, "session")?, "isRunning")?) || Wake::get(js, member)?.pending()?;
    Ok(member_status(false, false, running))
}

pub(super) fn access<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let disabled = js.equal(&js.get(options, "tools")?, &js.boolean(false));
    let access = crate::team::member_support::access(disabled, || -> JsResult<J, bool> {
        Ok(js.equal(&js.get(options, "tools")?, &js.string("reporting")))
    })?;
    Ok(access.map_or_else(|| js.boolean(false), |name| js.string(name)))
}

pub(super) fn idle<J: Js>(js: J, member: &J::Value, requested: J::Value) -> JsResult<J> {
    let idle = crate::team::member_support::idle(
        !js.is_undefined(&js.get(member, "wakeTask")?),
        || Ok(js.truthy(&js.get(&js.get(member, "session")?, "isRunning")?)),
        || Ok(!js.is_undefined(&js.get(member, "pendingStart")?)),
        || Wake::get(js, member)?.confirm_idle(requested),
    )?;
    Ok(js.boolean(idle))
}

fn routing<J: Js>(js: J, coordinating: &J::Value, member: &J::Value) -> JsResult<J> {
    let coordinating = js.truthy(coordinating);
    let disabled = !coordinating && js.equal(&js.opt_get(member, "access")?, &js.boolean(false));
    let guidance = crate::team::member_support::routing_guidance(coordinating, disabled);
    Ok(guidance.map_or_else(|| js.undefined(), |text| js.string(text)))
}

fn timeouts<J: Js>(js: J, hooks: &J::Value, options: &J::Value, default: J::Value) -> JsResult<J> {
    let fallback = |key, default| {
        let value = js.get(options, key)?;
        js.call(
            hooks,
            "timeoutValue",
            &[if js.nullish(&value) { default } else { value }],
        )
    };
    let optional = |key| {
        if js.is_undefined(&js.get(options, key)?) {
            return Ok(js.undefined());
        }
        js.call(hooks, "timeoutValue", &[js.get(options, key)?])
    };
    let dispose = fallback(
        "disposeTimeoutMs",
        js.number(f64::from(crate::team::teardown::DEFAULT_MS)),
    )?;
    let operation = optional("operationTimeoutMs")?;
    let observer = fallback(
        "observerTimeoutMs",
        js.number(f64::from(crate::team::defaults::OBSERVER_MS)),
    )?;
    let wait = optional("waitTimeoutMs")?;
    let minimum = fallback("minWaitTimeoutMs", default)?;
    let minimum = js.number(crate::team::defaults::wait_minimum(
        js.numeric(&minimum).unwrap_or_default(),
        js.numeric(&wait),
    ));
    js.record(&[
        ("disposeTimeoutMs", dispose),
        ("operationTimeoutMs", operation),
        ("observerTimeoutMs", observer),
        ("waitTimeoutMs", wait),
        ("minWaitTimeoutMs", minimum),
    ])
}

fn wait_schema<J: Js>(js: J, timeout: &J::Value, minimum: J::Value) -> JsResult<J> {
    let timeout = if js.is_undefined(timeout) {
        None
    } else {
        js.text(&js.global_call("String", std::slice::from_ref(timeout))?)
    };
    let minimum = js.text(&js.global_call("String", &[minimum])?).unwrap_or_default();
    let description = crate::team::member_support::wait_description(timeout.as_deref(), &minimum);
    js.record(&[
        ("type", js.string("object")),
        (
            "properties",
            js.record(&[
                (
                    "targets",
                    js.record(&[
                        ("type", js.string("array")),
                        ("items", js.record(&[("type", js.string("string"))])?),
                        ("minItems", js.number(1.0)),
                        ("description", js.string("Exact agent names returned by list_agents.")),
                    ])?,
                ),
                (
                    "timeoutMs",
                    js.record(&[("type", js.string("number")), ("description", js.string(&description))])?,
                ),
            ])?,
        ),
        ("required", js.array(&[js.string("targets")])?),
        ("additionalProperties", js.boolean(false)),
    ])
}
