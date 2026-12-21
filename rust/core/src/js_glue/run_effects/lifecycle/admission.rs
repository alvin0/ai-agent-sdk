//! Resolve the hook identity once. The lifecycle signal belongs to the
//! registration and outlives individual foreground requests.
use super::{Js, JsResult, live};

pub(in crate::js_glue::run_effects) fn admit<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let registration = at("1")?;
    let effect = at("2")?;
    let signal = at("3")?;
    let identity = at("4")?;
    let teardown = at("5")?;
    let decoder = at("6")?;
    let ports = at("7")?;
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
    let payload = live::invoke(js, (&decoder, &ports), "admissionPayload", &[request, selected])?;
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
    super::run(
        js,
        &js.array(&[
            js.undefined(),
            js.get_static(&registration, "callbacks")?,
            parameters,
            decoder,
            ports,
        ])?,
    )
}
