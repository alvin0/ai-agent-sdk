//! Close and interrupt share the same iterator fence. Interruption detaches
//! immediately and schedules return on a microtask. Failure closes inline.
use super::{Js, JsResult};
use crate::js_glue::promise::{Scope, promise};

pub(super) fn start<J: Js>(js: J, host: J::Value, facts: J::Value, interrupt: bool) -> JsResult<J> {
    let active = js.get_static(&facts, "active")?;
    if interrupt {
        let failure = super::failure_reason(js, &host, &facts)?;
        if js.is_undefined(&active) {
            return Ok(failure);
        }
        js.set_static(&facts, "failure", &failure)?;
        js.call_static(&facts, "detach", &[])?;
        let reason = js.get_static(&js.get_static(&facts, "signal")?, "reason")?;
        js.call_static(&js.get_static(&active, "cursor")?, "close", &[reason])?;
    }
    promise(js, move |scope| async move {
        let decoder = js.get_static(&host, "performWire")?;
        let call = |key, args: &[J::Value]| super::super::live::invoke(js, (&decoder, &host), key, args);
        let ended = if interrupt {
            js.undefined()
        } else {
            if js.is_undefined(&active) {
                return Err(js.error("Error", "No model stream is open"));
            }
            let reason = [js.new_instance("Error", &[js.get_static(&facts, "message")?])?];
            js.call_static(&js.get_static(&active, "cursor")?, "close", &reason)?;
            js.call_static(&js.get_static(&active, "controller")?, "abort", &reason)?;
            call("runStamp", &[])?
        };
        let result = async {
            let disposal = call(
                if interrupt { "deferReturn" } else { "returnStream" },
                std::slice::from_ref(&active),
            )?;
            if !js.is_undefined(&disposal) {
                teardown(js, &scope, (&host, &facts), disposal).await?;
            }
            if interrupt {
                attach_report(js, &scope, &host, (&active, &facts)).await?;
            }
            Ok(())
        }
        .await;
        js.call_static(&active, "dispose", &[])?;
        if let Err(error) = result {
            let rejection = js.record_static(&[("error", js.caught(error)?)])?;
            js.set_static(&facts, "rejection", &rejection)?;
        }
        if interrupt {
            let receipt = super::interrupted(js, &host, &facts)?;
            let pending = js.get_static(&receipt, "pending")?;
            if !js.is_undefined(&pending) {
                let report = scope.wait_result(Ok(pending)).await?;
                js.call_static(
                    &js.global_value("Reflect")?,
                    "deleteProperty",
                    &[receipt.clone(), js.string("pending")],
                )?;
                js.set_static(&receipt, "modelReport", &report)?;
            }
            return Ok(receipt);
        }
        settle(js, &scope, (&host, &facts), (&active, ended)).await
    })
}

async fn teardown<J: Js>(
    js: J,
    scope: &Scope<J>,
    (host, facts): (&J::Value, &J::Value),
    disposal: J::Value,
) -> JsResult<J, ()> {
    let timeout = js.get_static(facts, "timeout")?;
    let expired = js.call_static(host, "streamTeardown", std::slice::from_ref(&timeout))?;
    let seal = js.get_static(facts, "seal")?;
    let task = super::super::live::invoke(
        js,
        (&js.get_static(host, "performWire")?, host),
        "waitForHost",
        &[disposal, seal.clone(), timeout, expired.clone(), js.boolean(true)],
    );
    if let Err(error) = scope.wait_result(task).await {
        if !js.truthy(&js.opt_get_static(&seal, "aborted")?) {
            return Err(error);
        }
        js.caught(error)?;
        return Err(js.throw(expired));
    }
    Ok(())
}

async fn attach_report<J: Js>(
    js: J,
    scope: &Scope<J>,
    host: &J::Value,
    stream: (&J::Value, &J::Value),
) -> JsResult<J, ()> {
    let (active, facts) = stream;
    let pending = super::report(js, host, active, false)?;
    if !js.is_undefined(&pending) {
        let report = scope.wait_result(Ok(pending)).await?;
        js.set_static(facts, "report", &report)?;
    }
    Ok(())
}

async fn settle<J: Js>(
    js: J,
    scope: &Scope<J>,
    (host, facts): (&J::Value, &J::Value),
    (active, ended): (&J::Value, J::Value),
) -> JsResult<J> {
    let packet = super::closed(js, host, facts)?;
    let pending = js.get_static(&packet, "pending")?;
    let report = if js.is_undefined(&pending) {
        js.get_static(&packet, "report")?
    } else {
        scope.wait_result(Ok(pending)).await?
    };
    let settlement = js.call_static(facts, "finish", &[js.get_static(active, "publication")?, report, ended])?;
    if !js.is_undefined(&settlement) {
        js.call_static(facts, "remember", &[scope.wait_result(Ok(settlement)).await?])?;
    }
    js.get_static(&packet, "receipt")
}
