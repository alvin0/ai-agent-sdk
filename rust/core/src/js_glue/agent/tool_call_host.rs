use super::{Js, JsResult, overlay};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn approval_events<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let host = js.get(args, "0")?;
    let prepared = js.get(args, "1")?;
    let trace = js.get(args, "2")?;
    let waits = js.get(args, "3")?;
    let state = js.record(&[
        ("host", host.clone()),
        ("trace", trace),
        ("waits", waits.clone()),
        ("hooks", hooks),
    ])?;
    let request = bind_callback(js, &state, move |[state, request, _]| {
        promise(js, move |scope| publish(js, scope, state, request))
    })?;
    let prepared = overlay(js, prepared.clone(), &[])?;
    let options = overlay(js, js.get(&prepared, "options")?, &[("onApprovalRequest", request)])?;
    if !js.is_undefined(&js.get(&host, "accounting")?) || js.truthy(&waits) {
        let settled = bind_callback(js, &state, move |[state, status, error]| {
            settle(js, &state, status, error)
        })?;
        js.set(&options, "onApprovalSettled", &settled)?;
    }
    js.set(&prepared, "options", &options)?;
    Ok(prepared)
}

async fn publish<J: Js>(js: J, scope: Scope<J>, state: J::Value, request: J::Value) -> JsResult<J> {
    let resume = js.opt_call(&js.get(&state, "waits")?, "start", &[])?;
    js.set(&state, "resume", &resume)?;
    let host = js.get(&state, "host")?;
    let accounting = js.get(&host, "accounting")?;
    let operation = if js.nullish(&accounting) {
        js.undefined()
    } else {
        let call = js.get(&request, "callId")?;
        let data = js.record(&[
            ("action", js.string("approval")),
            ("toolName", js.get(&request, "toolName")?),
        ])?;
        let details = js.record(&[("toolCallId", call), ("data", data)])?;
        js.call(&accounting, "startOperation", &[js.string("user-input"), details])?
    };
    js.set(&state, "operation", &operation)?;
    let event = js.record(&[
        ("type", js.string("approval-request")),
        ("request", request),
        ("trace", js.get(&state, "trace")?),
    ])?;
    scope
        .wait_result(js.call(&js.get(&state, "hooks")?, "emitEvent", &[host, event]))
        .await?;
    Ok(js.undefined())
}

fn settle<J: Js>(js: J, state: &J::Value, status: J::Value, error: J::Value) -> JsResult<J> {
    let resume = js.get(state, "resume")?;
    if !js.nullish(&resume) {
        js.invoke(&resume, &js.undefined(), &[])?;
    }
    let operation = js.get(state, "operation")?;
    if !js.is_undefined(&operation) {
        let details = if js.is_undefined(&error) {
            js.object()?
        } else {
            js.record(&[("error", error)])?
        };
        let accounting = js.get(&js.get(state, "host")?, "accounting")?;
        js.opt_call(&accounting, "endOperation", &[operation, status, details])?;
        js.set(state, "operation", &js.undefined())?;
    }
    Ok(js.undefined())
}
