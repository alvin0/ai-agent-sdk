use super::{Js, JsResult, capture_effects, from_host};
use crate::js_glue::callback::callback_with;
use serde_json::Value;

pub(super) fn create<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let host = js.get_static(input, "3")?;
    let chain = js.get_static(&host, "chain")?;
    let state = js.array(&[chain, input.clone()])?;
    callback_with(js, &state, |js, state, _| {
        let chain = js.get_static(&state, "0")?;
        let input = js.get_static(&state, "1")?;
        open(js, &chain, &input)
    })
}

fn open<J: Js>(js: J, chain: &J::Value, input: &J::Value) -> JsResult<J> {
    let mut next = callback_with(js, input, |js, input, _| base_stream(js, &input))?;
    let mut stream = js.undefined();
    capture_effects(
        js,
        crate::runtime::registry::stream_middleware,
        |name, payload| match name {
            "length" => from_host(js, js.get_static(chain, "length")?),
            "wrap" => {
                let index = payload.as_u64().unwrap_or_default().to_string();
                let middleware = js.get(chain, &index)?;
                if !js.is_undefined(&middleware) {
                    next = wrapper(js, middleware, next.clone(), input)?;
                }
                Ok(Value::Null)
            }
            "open" => {
                stream = js.invoke(&next, &js.undefined(), &[])?;
                Ok(Value::Null)
            }
            _ => Err(js.error("Error", "Unknown registry stream effect")),
        },
    )?;
    Ok(stream)
}

fn wrapper<J: Js>(js: J, middleware: J::Value, next: J::Value, input: &J::Value) -> JsResult<J> {
    let state = js.array(&[middleware, js.get_static(input, "0")?, next, js.get_static(input, "1")?])?;
    callback_with(js, &state, |js, state, _| {
        let middleware = js.get_static(&state, "0")?;
        let options = js.get_static(&state, "1")?;
        let next = js.get_static(&state, "2")?;
        let context = js.get_static(&state, "3")?;
        js.invoke(&middleware, &js.undefined(), &[options, next, context])
    })
}

fn base_stream<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let host = js.get_static(input, "3")?;
    let args = js.record_static(&[
        ("options", js.get_static(input, "0")?),
        ("context", js.get_static(input, "1")?),
        ("onDispatch", js.get_static(input, "2")?),
        ("maxCatalogBytes", js.get_static(&host, "maxCatalogBytes")?),
        ("defaults", js.get_static(&host, "defaults")?),
        ("registration", js.get_static(&host, "registration")?),
        ("registeredAdapter", js.get_static(&host, "registeredAdapter")?),
    ])?;
    if !js.is_undefined(&js.get_static(&host, "prepared")?) {
        js.set_static(&args, "prepared", &js.get_static(&host, "prepared")?)?;
    }
    js.invoke(&js.get_static(input, "4")?, &js.undefined(), &[args])
}
