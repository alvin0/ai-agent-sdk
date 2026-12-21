use super::{Js, JsResult, arg, invoke, policy, suppress};
use crate::js_glue::{
    callback::callback_with,
    promise::{Scope, promise, race_abort},
};
use std::slice::from_ref;

pub(super) fn stream<J: Js>(
    js: J,
    body: J::Value,
    [limit, timeout, lifetime]: [J::Value; 3],
    hooks: J::Value,
) -> JsResult<J> {
    let signal = js.get(&lifetime, "signal")?;
    let reader = js.call(&body, "getReader", &[])?;
    let state = js.record(&[
        ("signal", signal),
        ("dispose", js.get(&lifetime, "dispose")?),
        ("reader", reader),
        ("limit", limit),
        ("timeout", timeout),
        ("hooks", hooks),
        ("bytes", js.number(0.0)),
    ])?;
    let start = callback_with(js, &state, |js, state, args| {
        js.set(&state, "controller", &arg(js, args, 0))?;
        let signal = js.get(&state, "signal")?;
        let abort = callback_with(js, &state, |js, state, _| abort_body(js, &state))?;
        js.set(&state, "abort", &abort)?;
        js.listen(&signal, &abort)?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            abort_body(js, &state)?;
        }
        Ok(js.undefined())
    })?;
    let pull = callback_with(js, &state, |js, state, args| {
        let controller = arg(js, args, 0);
        promise(js, |scope| pull_body(js, scope, state, controller))
    })?;
    let cancel = callback_with(js, &state, |js, state, args| {
        let reason = arg(js, args, 0);
        promise(js, |scope| async move {
            settle(js, &state)?;
            scope.wait_result(cancel_reader(js, &state, reason)).await?;
            Ok(js.undefined())
        })
    })?;
    js.new_instance(
        "ReadableStream",
        &[js.record(&[("start", start), ("pull", pull), ("cancel", cancel)])?],
    )
}

fn settled<J: Js>(js: J, state: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.get(state, "settled")?))
}

fn settle<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    if !settled(js, state)? {
        js.set(state, "settled", &js.boolean(true))?;
        js.unlisten(&js.get(state, "signal")?, &js.get(state, "abort")?)?;
        js.invoke(&js.get(state, "dispose")?, &js.undefined(), &[])?;
    }
    Ok(())
}

fn abort_body<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    if !settled(js, state)? {
        let mut reason = js.get(&js.get(state, "signal")?, "reason")?;
        if js.nullish(&reason) {
            reason = js.new_instance("Error", &[js.string("MCP HTTP response body was aborted")])?;
        }
        settle(js, state)?;
        js.opt_call(&js.get(state, "controller")?, "error", from_ref(&reason))?;
        cancel_reader(js, state, reason)?;
    }
    Ok(js.undefined())
}

fn cancel_reader<J: Js>(js: J, state: &J::Value, reason: J::Value) -> JsResult<J> {
    let pending = js.call(&js.get(state, "reader")?, "cancel", &[reason])?;
    let pending = suppress(js, &pending)?;
    invoke(
        js,
        &js.get(state, "hooks")?,
        "waitForSettlement",
        &[pending, js.get(state, "timeout")?],
    )
}

async fn pull_body<J: Js>(js: J, scope: Scope<J>, state: J::Value, controller: J::Value) -> JsResult<J> {
    if settled(js, &state)? {
        return Ok(js.undefined());
    }
    let step = async {
        let signal = js.get(&state, "signal")?;
        let pending = js.call(&js.get(&state, "reader")?, "read", &[])?;
        let raced = race_abort(js, &pending, signal, "MCP operation aborted");
        if raced.is_err() {
            suppress(js, &pending)?;
        }
        let next = scope.wait_result(raced).await?;
        if js.truthy(&js.get(&next, "done")?) {
            settle(js, &state)?;
            return js.call(&controller, "close", &[]);
        }
        let value = js.get(&next, "value")?;
        let bytes = js.numeric(&js.get(&state, "bytes")?).unwrap_or_default();
        let size = js.numeric(&js.get(&value, "byteLength")?).unwrap_or(f64::NAN);
        let received = js.number(bytes + size);
        js.set(&state, "bytes", &received)?;
        let facts = js.record(&[("bytes", received), ("limit", js.get(&state, "limit")?)])?;
        if let Err(error) = policy(js, "bodyLimit", facts) {
            let error = js.caught(error)?;
            settle(js, &state)?;
            js.call(&controller, "error", from_ref(&error))?;
            scope.wait_result(cancel_reader(js, &state, error)).await?;
            return Ok(js.undefined());
        }
        js.call(&controller, "enqueue", &[value])
    }
    .await;
    if let Err(error) = step {
        let error = js.caught(error)?;
        if !settled(js, &state)? {
            settle(js, &state)?;
            js.call(&controller, "error", &[error])?;
        }
    }
    Ok(js.undefined())
}
