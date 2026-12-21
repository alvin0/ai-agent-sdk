use super::{Js, JsResult, Scope, arg, callback_with, http_failure, promise};

pub(super) fn bounded<J: Js>(js: J, response: J::Value, limit: J::Value, close: J::Value) -> JsResult<J> {
    let body = js.get(&response, "body")?;
    if js.nullish(&body) {
        launch_close(js, close)?;
        return Ok(response);
    }
    let declared = js.call(&js.get(&response, "headers")?, "get", &[js.string("content-length")])?;
    let maximum = js.numeric(&limit).unwrap_or_default();
    if !js.nullish(&declared) {
        let size = js.numeric(&js.global_call("Number", &[declared])?).unwrap_or(f64::NAN);
        if size > maximum {
            js.call(&js.get(&response, "body")?, "cancel", &[])?;
            launch_close(js, close)?;
            return http_failure(js, true);
        }
    }
    let reader = js.call(&js.get(&response, "body")?, "getReader", &[])?;
    let state = js.record(&[
        ("reader", reader),
        ("close", close),
        ("limit", limit),
        ("closed", js.boolean(false)),
        ("bytes", js.number(0.0)),
    ])?;
    let pull = callback_with(js, &state, |js, state, args| {
        let controller = arg(js, args, 0);
        promise(js, |scope| deliver(js, scope, state, controller))
    })?;
    let cancel = callback_with(js, &state, |js, state, args| {
        let reason = arg(js, args, 0);
        promise(js, move |scope| async move {
            let result = scope
                .wait_result(js.call(&js.get(&state, "reader")?, "cancel", &[reason]))
                .await;
            finish(js, &scope, &state).await?;
            result?;
            Ok(js.undefined())
        })
    })?;
    let body = js.new_instance("ReadableStream", &[js.record(&[("pull", pull), ("cancel", cancel)])?])?;
    let init = js.record(&[
        ("status", js.get(&response, "status")?),
        ("statusText", js.get(&response, "statusText")?),
        ("headers", js.get(&response, "headers")?),
    ])?;
    js.new_instance("Response", &[body, init])
}

async fn deliver<J: Js>(js: J, scope: Scope<J>, state: J::Value, controller: J::Value) -> JsResult<J> {
    if let Err(error) = read_and_deliver(js, &scope, &state, &controller).await {
        finish(js, &scope, &state).await?;
        js.call(&controller, "error", &[js.caught(error)?])?;
    }
    Ok(js.undefined())
}

async fn read_and_deliver<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, controller: &J::Value) -> JsResult<J, ()> {
    let reader = js.get(state, "reader")?;
    let next = scope.wait_result(js.call(&reader, "read", &[])).await?;
    if js.truthy(&js.get(&next, "done")?) {
        js.call(controller, "close", &[])?;
        return finish(js, scope, state).await;
    }
    let bytes = js.numeric(&js.get(state, "bytes")?).unwrap_or_default();
    let chunk = js.get(&next, "value")?;
    let size = js.numeric(&js.get(&chunk, "byteLength")?).unwrap_or(f64::NAN);
    js.set(state, "bytes", &js.number(bytes + size))?;
    let limit = js.numeric(&js.get(state, "limit")?).unwrap_or_default();
    if bytes + size > limit {
        scope.wait_result(js.call(&reader, "cancel", &[])).await?;
        finish(js, scope, state).await?;
        let error = js.new_instance("RangeError", &[js.string("MCP response exceeded maxResponseBytes")])?;
        js.call(controller, "error", &[error])?;
    } else {
        js.call(controller, "enqueue", &[chunk])?;
    }
    Ok(())
}

async fn finish<J: Js>(js: J, scope: &Scope<J>, state: &J::Value) -> JsResult<J, ()> {
    if !js.truthy(&js.get(state, "closed")?) {
        js.set(state, "closed", &js.boolean(true))?;
        settle_close(js, scope, &js.get(state, "close")?).await;
    }
    Ok(())
}

fn launch_close<J: Js>(js: J, close: J::Value) -> JsResult<J, ()> {
    promise(js, |scope| async move {
        settle_close(js, &scope, &close).await;
        Ok(js.undefined())
    })?;
    Ok(())
}

pub(super) async fn settle_close<J: Js>(js: J, scope: &Scope<J>, close: &J::Value) {
    let _ = scope.wait_result(js.invoke(close, &js.undefined(), &[])).await;
}
