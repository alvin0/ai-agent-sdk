use crate::js_glue::{Js, JsResult, callback::callback_with, promise::promise};
use crate::provider_http::field::{Recovery, Route};

pub(super) fn bind<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let primary = js.get(&args, "1")?;
    let state = js.record(&[
        ("adapter", js.get(&args, "0")?),
        ("primary", primary.clone()),
        ("fallback", js.get(&args, "2")?),
        ("reject", js.get(&js.get(&args, "3")?, "isFieldRejection")?),
        ("hooks", hooks),
        ("disabled", js.boolean(false)),
    ])?;
    let bridge = js.object()?;
    for key in [
        "providerInfo",
        "providerRetryPolicy",
        "listModels",
        "modelCatalog",
        "resolveModel",
    ] {
        let forward = callback_with(js, &primary, move |js, primary, args| js.call(&primary, key, args))?;
        js.set(&bridge, key, &forward)?;
    }
    let prepare = callback_with(js, &state, |js, state, args| {
        let args = js.array(args)?;
        promise(js, |scope| async move {
            let args = js.elements(&args)?;
            if route(js, &state)? == Route::Fallback {
                return js.call(&js.get(&state, "fallback")?, "prepareCall", &args);
            }
            let primary = scope
                .wait_result(js.call(&js.get(&state, "primary")?, "prepareCall", &args))
                .await?;
            let model = js.get(&primary, "model")?;
            let data = js.array(&[state, primary, js.array(&args)?])?;
            let stream = callback_with(js, &data, |js, data, args| {
                dispatch(
                    js,
                    [js.get(&data, "0")?, js.get(&data, "1")?, js.get(&data, "2")?],
                    args,
                )
            })?;
            js.record(&[("model", model), ("stream", stream)])
        })
    })?;
    js.set(&bridge, "prepareCall", &prepare)?;
    let stream = callback_with(js, &state, |js, state, args| {
        if route(js, &state)? == Route::Fallback {
            return js.call(&js.get(&state, "fallback")?, "stream", args);
        }
        dispatch(js, [state.clone(), js.get(&state, "primary")?, js.undefined()], args)
    })?;
    js.set(&bridge, "stream", &stream)?;
    Ok(bridge)
}

fn route<J: Js>(js: J, state: &J::Value) -> JsResult<J, Route> {
    Ok(Route::select(js.equal(&js.get(state, "disabled")?, &js.boolean(true))))
}

fn dispatch<J: Js>(js: J, [state, primary, prepare]: [J::Value; 3], args: &[J::Value]) -> JsResult<J> {
    let args = js.array(args)?;
    let frame = js.record(&[
        ("state", state.clone()),
        ("primary", primary),
        ("prepare", prepare),
        ("args", args),
    ])?;
    let select = callback_with(js, &frame, |js, frame, _| {
        let state = js.get(&frame, "state")?;
        let use_primary = route(js, &state)? == Route::Primary;
        js.set(&frame, "usePrimary", &js.boolean(use_primary))?;
        if !use_primary {
            return js.record(&[("pending", fallback(js, frame)?)]);
        }
        let stream = js.call(
            &js.get(&frame, "primary")?,
            "stream",
            &js.elements(&js.get(&frame, "args")?)?,
        )?;
        js.record(&[("stream", stream)])
    })?;
    let recover = callback_with(js, &frame, |js, frame, args| {
        let error = args.first().cloned().unwrap_or_else(|| js.undefined());
        let state = js.get(&frame, "state")?;
        let dispatched = Route::select(!js.truthy(&js.get(&frame, "usePrimary")?));
        match dispatched.recover(|| classify(js, &state, &error))? {
            Recovery::Propagate => Err(js.throw(error)),
            Recovery::Disable => {
                js.set(&state, "disabled", &js.boolean(true))?;
                fallback(js, frame)
            }
        }
    })?;
    js.call(&js.get(&state, "hooks")?, "delegate", &[select, recover])
}

fn classify<J: Js>(js: J, state: &J::Value, error: &J::Value) -> JsResult<J, bool> {
    let data = js.array(&[state.clone(), error.clone()])?;
    let reject = callback_with(js, &data, |js, data, _| {
        let state = js.get(&data, "0")?;
        let reject = js.get(&state, "reject")?;
        let adapter = js.get(&state, "adapter")?;
        js.invoke(&reject, &adapter, &[js.get(&data, "1")?])
    })?;
    let facts = js.array(&[js.get(state, "disabled")?, js.boolean(true)])?;
    let effects = js.record(&[("reject", reject)])?;
    let classified = js.call(
        &js.get(state, "hooks")?,
        "policy",
        &[js.string("fieldFallback"), facts, effects],
    )?;
    Ok(js.truthy(&classified))
}

fn fallback<J: Js>(js: J, frame: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let state = js.get(&frame, "state")?;
        let adapter = js.get(&state, "fallback")?;
        let prepare = js.get(&frame, "prepare")?;
        let stream = if js.is_undefined(&prepare) {
            scope.checkpoint().await?;
            adapter
        } else {
            let args = js.elements(&prepare)?;
            scope.wait_result(js.call(&adapter, "prepareCall", &args)).await?
        };
        let stream = js.call(&stream, "stream", &js.elements(&js.get(&frame, "args")?)?)?;
        js.record(&[("stream", stream)])
    })
}
