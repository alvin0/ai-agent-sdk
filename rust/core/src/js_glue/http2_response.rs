mod body;

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let first = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("headers") => headers(js, &hooks, first),
        Some("cancel") => {
            cancel(js, &first, js.get(args, "2")?, &hooks)?;
            Ok(js.undefined())
        }
        Some("create") => create(js, &hooks, first, args),
        _ => Err(js.error("TypeError", "Unknown HTTP/2 response operation")),
    }
}

fn headers<J: Js>(js: J, hooks: &J::Value, incoming: J::Value) -> JsResult<J> {
    let entries = js.call(hooks, "policy", &[js.string("http2.responseHeaders"), incoming])?;
    js.new_instance("Headers", &[entries])
}

fn cancel<J: Js>(js: J, stream: &J::Value, reason: J::Value, hooks: &J::Value) -> JsResult<J, ()> {
    if js.truthy(&js.get(stream, "destroyed")?)
        || (js.truthy(&js.get(stream, "readableEnded")?) && js.truthy(&js.get(stream, "writableFinished")?))
    {
        return Ok(());
    }
    if !js.truthy(&js.get(stream, "closed")?) {
        js.call(stream, "close", &[js.get(hooks, "cancelCode")?])?;
    }
    js.call(stream, "destroy", &[reason])?;
    Ok(())
}

fn create<J: Js>(js: J, hooks: &J::Value, stream: J::Value, args: &J::Value) -> JsResult<J> {
    let incoming = js.get(args, "2")?;
    let request = js.get(args, "3")?;
    let options = js.get(args, "4")?;
    let status = js.global_call("Number", &[js.get(&incoming, ":status")?])?;
    let headers = headers(js, hooks, incoming)?;
    let facts = js.record(&[("method", js.get(&request, "method")?), ("status", status.clone())])?;
    let empty = js.call(hooks, "policy", &[js.string("http2.emptyBody"), facts])?;
    let state = if js.truthy(&empty) {
        js.call(&stream, "resume", &[])?;
        None
    } else {
        let encoding = js.call(&headers, "get", &[js.string("content-encoding")])?;
        let facts = js.record(&[("encoding", encoding)])?;
        let decoder = js.call(hooks, "policy", &[js.string("http2.decoder"), facts])?;
        let source = if let Some(name) = js.text(&decoder).filter(|name| !name.is_empty()) {
            let source = js.call(&js.get(hooks, "decoders")?, &name, &[])?;
            let done = js.function(move |_| Ok(js.undefined()))?;
            js.call(hooks, "pipeline", &[stream.clone(), source.clone(), done])?;
            source
        } else {
            stream.clone()
        };
        Some(js.record(&[
            ("stream", stream),
            ("source", source),
            ("options", options),
            ("hooks", hooks.clone()),
        ])?)
    };
    let body = match &state {
        Some(state) => body::stream(js, state)?,
        None => js.null(),
    };
    let init = js.record(&[("status", status), ("headers", headers)])?;
    let response = js.new_instance("Response", &[body.clone(), init])?;
    let href = js.get(&js.get(&request, "url")?, "href")?;
    define(js, &response, "url", href)?;
    if js.truthy(&js.get(&request, "redirected")?) {
        define(js, &response, "redirected", js.boolean(true))?;
    }
    if let Some(state) = state {
        body::watch_drop(js, &response, body, state)?;
    }
    Ok(response)
}

fn define<J: Js>(js: J, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    let descriptor = js.record(&[("value", value)])?;
    js.call(
        &js.global_value("Object")?,
        "defineProperty",
        &[target.clone(), js.string(key), descriptor],
    )?;
    Ok(())
}
