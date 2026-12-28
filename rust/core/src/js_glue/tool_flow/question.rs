//! The clarification tool of a program. The engine asks the person, as it does for a call of the
//! model, so the body of the tool only gives its arguments back.
use super::{Js, JsResult, control, reply};
use crate::agent_mode::control_names::REQUEST_USER_INPUT;

pub(in crate::js_glue) fn tool<J: Js>(js: J, host: &J::Value, [interactive, broker]: [J::Value; 2]) -> JsResult<J> {
    if js.is_undefined(&broker) {
        return Ok(js.undefined());
    }
    let tool = js.object()?;
    js.spread(&tool, js.call_static(host, "clarificationSchema", &[interactive])?)?;
    js.spread(&tool, control::tool(js, &js.string(REQUEST_USER_INPUT))?)?;
    js.extend(&tool, &[("awaitsPerson", js.boolean(true))])?;
    js.call_static(host, "markValidatedControl", &[tool])
}

/// What the broker answered. The engine decides whether a thrown value ends the run.
pub(in crate::js_glue) fn answer<J: Js>(js: J, [answer, fault]: [J::Value; 2]) -> JsResult<J> {
    if js.text(&js.get_static(&answer, "kind")?).as_deref() != Some("failed") {
        return Ok(answer);
    }
    let [kind, id, cause] = js.read_slots(&answer, ["kind", "requestId", "cause"])?;
    let fault = js.invoke(&fault, &js.undefined(), &[cause])?;
    js.record_static(&[
        ("kind", kind),
        ("requestId", id),
        ("thrown", reply::thrown(js, &fault)?),
    ])
}
