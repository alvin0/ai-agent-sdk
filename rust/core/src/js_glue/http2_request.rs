use super::{
    Js, JsResult,
    promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("prepare") => {
            let init = js.get(args, "2")?;
            promise(js, |scope| prepare(js, scope, input, init))
        }
        Some("headers") => headers(js, &input, hooks),
        _ => Err(js.error("TypeError", "Unknown HTTP/2 request operation")),
    }
}

async fn prepare<J: Js>(js: J, scope: Scope<J>, input: J::Value, init: J::Value) -> JsResult<J> {
    let constructor = js.global_value("Request")?;
    let request = js.construct(&constructor, &[input.clone(), init.clone()])?;
    let stream = js.is_instance(&js.opt_get(&init, "body")?, &js.global_value("ReadableStream")?)?;
    let body = js.get(&request, "body")?;
    let bytes = if js.nullish(&body) || stream {
        js.undefined()
    } else {
        let buffer = scope.wait_result(js.call(&request, "arrayBuffer", &[])).await?;
        js.new_instance("Uint8Array", &[buffer])?
    };
    let url = js.new_instance("URL", &[js.get(&request, "url")?])?;
    let headers = js.new_instance("Headers", &[js.get(&request, "headers")?])?;
    let output = js.record(&[
        ("url", url),
        ("method", js.get(&request, "method")?),
        ("headers", headers),
        ("bytes", bytes),
        (
            "stream",
            if stream && !js.nullish(&body) {
                body
            } else {
                js.undefined()
            },
        ),
    ])?;
    let caller = js.opt_get(&init, "signal")?;
    let signal = if !js.is_undefined(&caller) {
        let supplied = js.get(&init, "signal")?;
        if js.nullish(&supplied) {
            js.get(&request, "signal")?
        } else {
            supplied
        }
    } else if js.is_instance(&input, &constructor)? {
        let signal = js.get(&input, "signal")?;
        js.define(&output, "signalOwner", &input)?;
        signal
    } else {
        js.get(&request, "signal")?
    };
    js.define(&output, "signal", &signal)?;
    js.define(&output, "redirect", &js.get(&request, "redirect")?)?;
    Ok(output)
}

fn headers<J: Js>(js: J, prepared: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let url = js.get(prepared, "url")?;
    let pathname = js.text(&js.get(&url, "pathname")?).unwrap_or_default();
    let search = js.text(&js.get(&url, "search")?).unwrap_or_default();
    let headers = js.call(&js.global_value("Array")?, "from", &[js.get(prepared, "headers")?])?;
    let input = js.record(&[
        ("method", js.get(prepared, "method")?),
        ("path", js.string(&format!("{pathname}{search}"))),
        ("headers", headers),
        ("bytes", js.opt_get(&js.get(prepared, "bytes")?, "byteLength")?),
    ])?;
    js.call(hooks, "policy", &[js.string("http2.requestHeaders"), input])
}
