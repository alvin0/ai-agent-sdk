use super::{Js, JsResult, callback, leaf_effect};
use serde_json::{Value, json};

pub(super) fn release_once<J: Js>(js: J, action: J::Value) -> JsResult<J> {
    let state = js.record_static(&[("pending", action)])?;
    callback::bind_callback(js, &state, move |[state, _, _]| {
        let release = js.get_static(&state, "pending")?;
        js.set_static(&state, "pending", &js.undefined())?;
        if !js.nullish(&release) {
            callback::call_sync(js, "release", || js.invoke(&release, &js.undefined(), &[]))?;
        }
        Ok(js.undefined())
    })
}

pub(super) fn assert_never<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let value = js.get_static(args, "0")?;
    let context = js.get_static(args, "1")?;
    let rendered = callback::call_sync(js, "stringify", || {
        let json = js.call_static(&js.global_value("JSON")?, "stringify", std::slice::from_ref(&value))?;
        if js.nullish(&json) {
            js.global_call("String", &[value])
        } else {
            Ok(json)
        }
    })?;
    let context = if js.is_undefined(&context) {
        Value::Null
    } else {
        text(js, context)?
    };
    let value = text(js, rendered)?;
    let input = json!({"context": context, "value": value});
    let message = leaf_effect::leaf(js, "assertNeverMessage", &input, |_, _| Ok(Value::Null))?;
    let error = js.new_instance("Error", &[leaf_effect::decode(js, &message)?])?;
    Err(js.throw(error))
}

fn text<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    leaf_effect::encode(js, js.call_static(&js.string(""), "concat", &[value])?)
}
