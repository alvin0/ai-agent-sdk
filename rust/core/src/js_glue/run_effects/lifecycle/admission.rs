//! Resolve the hook identity once. The lifecycle signal belongs to the
//! registration and outlives individual foreground requests.
use super::{Js, JsResult};

pub(in crate::js_glue::run_effects) fn admit<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [registration, effect, signal, identity, teardown, decoder, ports] =
        js.read_slots(args, ["1", "2", "3", "4", "5", "6", "7"])?;
    let teardown = if js.is_undefined(&teardown) {
        js.boolean(false)
    } else {
        teardown
    };
    let request = js.get_static(&effect, "request")?;
    let selected = js.object()?;
    let overridden = !js.is_undefined(&identity);
    let conversation = js.get_static(if overridden { &identity } else { &effect }, "conversationId")?;
    if !overridden || !js.is_undefined(&conversation) {
        js.set_static(&selected, "conversationId", &conversation)?;
    }
    for key in ["runId", "agentId", "agentType", "turn", "step"] {
        if overridden && key == "runId" {
            continue;
        }
        let value = js.get_static(&effect, key)?;
        if !js.is_undefined(&value) {
            js.set_static(&selected, key, &value)?;
        }
    }
    let wave = js.get_static(&request, "wave")?;
    let payload = payload(js, &request, selected)?;
    let approval = js.equal(
        &js.get_static(&payload, "notificationType")?,
        &js.string("approval-pending"),
    );
    let parameters = js.record_static(&[
        ("wave", wave),
        ("payload", payload),
        ("foreground", signal),
        ("awaitForegroundTeardown", teardown),
        ("background", js.get_static(&registration, "signal")?),
        (
            "completeBackground",
            js.get_static(&registration, "completeBackground")?,
        ),
    ])?;
    let reply = super::run(
        js,
        &js.array(&[
            js.undefined(),
            js.get_static(&registration, "callbacks")?,
            parameters,
            decoder,
            ports,
        ])?,
    )?;
    if !approval {
        return Ok(reply);
    }
    // A synchronous notice must leave time for the reader to hear the permission message.
    js.call_static(&js.global_value("Promise")?, "resolve", &[reply])
}

fn payload<J: Js>(j: J, request: &J::Value, out: J::Value) -> JsResult<J> {
    let p = j.get_static(request, "payload")?;
    let kind = j.text(&j.get_static(&p, "kind")?);

    let assign = |name, value| j.set_static(&out, name, &value);
    let field = |name| assign(name, j.get_static(&p, name)?);
    match kind.as_deref() {
        Some("notification") => {
            field("notificationType")?;
            field("message")?;
        }
        Some("stopFailure") => {
            field("reason")?;
            let failure = j.get_static(&j.get_static(&p, "reason")?, "failure")?;
            let error = if j.truthy(&j.get_static(&p, "uncoded")?) {
                j.record_static(&[("message", j.get_static(&failure, "message")?)])?
            } else {
                failure
            };
            assign("error", error)?;
        }
        Some("stop") => {
            field("reason")?;
            field("lastAssistantMessage")?;
            field("stopHookActive")?;
        }
        Some("userPromptSubmit") => {
            field("prompt")?;
            field("message")?;
        }
        _ => {
            let intent = j.get_static(&p, "intent")?;
            let get = |name| j.get_static(&intent, name);
            let nested = |key, name| j.get_static(&get(key)?, name);
            match j.text(&get("kind")?).as_deref() {
                Some("subagentStart") => j.spread(&out, get("worker")?)?,
                Some("subagentStop") => {
                    assign("agentId", nested("worker", "agentId")?)?;
                    assign("agentType", nested("worker", "agentType")?)?;
                    assign("lastAssistantMessage", get("lastAssistantMessage")?)?;
                    assign("stopHookActive", get("stopHookActive")?)?;
                }
                Some("end") => assign("reason", get("reason")?)?,
                Some("start") => assign("source", get("source")?)?,
                Some("instructionsLoaded") => {
                    assign("source", get("id")?)?;
                    assign("loadReason", get("loadReason")?)?;
                }
                Some("preModelSwitch" | "postModelSwitch") => {
                    assign("fromProvider", nested("from", "provider")?)?;
                    assign("fromModel", nested("from", "model")?)?;
                    assign("toProvider", nested("to", "provider")?)?;
                    assign("toModel", nested("to", "model")?)?;
                }
                _ => return Ok(j.undefined()),
            }
        }
    }
    Ok(out)
}
