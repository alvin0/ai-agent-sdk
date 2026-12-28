//! Run the callbacks around a tool body as the chain that the application wrote. The body starts when
//! a callback asks for it. A callback can call `next` again, later, or never, and it goes on after an
//! abort.
use super::*;
use crate::run_engine::{WireFault, body_result, late_body_result};

pub(super) fn start<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let [indexes, policies, context] = js.read_slots(&state, ["indexes", "policies", "context"])?;
    let mut next = js.call_static(&state, "wrapBody", &[bind_shared(js, "around-body", &state, body)?])?;
    for index in js.elements(&indexes)?.into_iter().rev() {
        let policy = at(js, &policies, &index)?;
        let hook = js.opt_get_static(&policy, "around")?;
        if js.is_undefined(&hook) {
            return Err(js.error("Error", missing("around")));
        }
        let link = js.record_static(&[
            ("hook", hook),
            ("policy", policy),
            ("context", context.clone()),
            ("next", next),
        ])?;
        next = js.call_static(&state, "wrapLink", &[bind_shared(js, "around-link", &link, enter)?])?;
    }
    let accepted = bind_shared(js, "around-accept", &state, accept)?;
    let failed = bind_shared(js, "around-failed", &state, |js, [state, cause, _]| {
        reply::hook_fault(js, &state, cause)
    })?;
    js.call_static(&state, "observe", &[next, accepted, failed])
}

fn enter<J: Js>(js: J, [link, _, _]: [J::Value; 3]) -> JsResult<J> {
    let [hook, policy, context, next] = js.read_slots(&link, ["hook", "policy", "context", "next"])?;
    let method = js.get_static(&hook, "call")?;
    js.invoke(&method, &hook, &[policy, context, next])
        .or_else(|error| js.member_failure(&method, "hook.call", error))
}

fn body<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let outcome = js.call_static(&state, "body", &[])?;
    if js.is_instance(&outcome, &live(js, "Promise")?)? {
        return js.call_static(&outcome, "then", &[bind_shared(js, "around-settled", &state, settled)?]);
    }
    settled(js, [state, outcome, js.undefined()])
}

/// What a callback gets from `next`: the result of the body, or the value that the body threw.
fn settled<J: Js>(js: J, [state, outcome, _]: [J::Value; 3]) -> JsResult<J> {
    let kind = js.text(&js.get_static(&outcome, "kind")?).unwrap_or_default();
    let thrown = |address: J::Value| at(js, &js.get_static(&state, "errors")?, &address);
    let json = |value: J::Value| js.stringify(value).map(|text| js.text(&text).unwrap_or_default());
    let written = match kind.as_str() {
        "result" => {
            let result = js.get_static(&outcome, "result")?;
            let unshared = js.get_static(&result, "unshared")?;
            if !js.is_undefined(&unshared) {
                return Err(js.throw(thrown(js.get_static(&unshared, "error")?)?));
            }
            body_result(&json(result)?)
        }
        "timedOut" => late_body_result(&json(js.get_static(&state, "deadline")?)?),
        _ => return Err(js.throw(thrown(js.get_static(&outcome, "error")?)?)),
    };
    let text = written.map_err(|error: WireFault| js.error("Error", &error.to_string()))?;
    let result = review::continuation(js, js.parse(js.string(&text))?)?;
    if js.truthy(&js.get_static(&result, "isError")?) {
        let meta = js.get_static(&result, "meta")?;
        if !js.is_undefined(&meta) {
            js.set_static(&state, "failureMeta", &meta)?;
            js.call_static(
                &js.global_value("Reflect")?,
                "deleteProperty",
                &[result.clone(), js.string("meta")],
            )?;
        }
    }
    Ok(result)
}

fn accept<J: Js>(js: J, [state, result, _]: [J::Value; 3]) -> JsResult<J> {
    let result = with_failure_metadata(js, &state, result)?;
    reply::result(js, &js.get_object_static(&state, "host")?, &result)?;
    js.record_static(&[("kind", js.string("returned")), ("result", result)])
}

fn with_failure_metadata<J: Js>(js: J, state: &J::Value, result: J::Value) -> JsResult<J> {
    let meta = js.get_static(state, "failureMeta")?;
    if js.is_undefined(&meta)
        || !js.truthy(&js.get_static(&result, "isError")?)
        || !js.is_undefined(&js.get_static(&result, "meta")?)
    {
        return Ok(result);
    }
    let copy = js.object()?;
    js.spread(&copy, result)?;
    js.set_static(&copy, "meta", &meta)?;
    Ok(copy)
}
