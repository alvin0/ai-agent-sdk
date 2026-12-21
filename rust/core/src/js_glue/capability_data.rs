use super::{Js, JsResult, Type, callback, leaf_effect, sync_policy};
use crate::leaf::capability_data;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.get_static(args, "1")?;
    match operation.as_str() {
        "objectValue" => valid_object(js, input),
        "ownData" => own_data(
            js,
            input,
            js.get_static(args, "2")?,
            js.truthy(&js.get_static(args, "3")?),
        ),
        "boundedText" => {
            let maximum = js.numeric(&js.get_static(args, "2")?).unwrap_or(f64::NAN);
            let text = if js.type_of(&input) == Type::String {
                leaf_effect::encode(js, input.clone())?
            } else {
                serde_json::Value::Null
            };
            capability_data::bounded_text(text.as_str(), maximum)
                .map_err(|error| sync_policy::default_fault(js, error))?;
            Ok(input)
        }
        "arrayData" => array_data(js, input, js.get_static(args, "2")?),
        "optionalAbortSignal" => signal(js, input),
        "capturedMethod" | "capturedOptionalMethod" => capture(
            js,
            input,
            js.get_static(args, "2")?,
            operation == "capturedOptionalMethod",
        ),
        _ => Err(js.error("TypeError", "Unknown capability data operation")),
    }
}

pub(super) fn valid_object<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.type_of(&value) == Type::Object && !js.is_array(&value)? {
        Ok(value)
    } else {
        Err(js.error("TypeError", "Expected a composition data object"))
    }
}

pub(super) fn own_data<J: Js>(js: J, value: J::Value, key: J::Value, required: bool) -> JsResult<J> {
    let descriptor = callback::call_sync(js, "ownCapabilityData", || {
        js.call_static(&js.global_value("Object")?, "getOwnPropertyDescriptor", &[value, key])
    })?;
    if js.is_undefined(&descriptor) {
        if required {
            return Err(js.error("TypeError", "Required composition data field is absent"));
        }
        return Ok(js.undefined());
    }
    if !js.has(&descriptor, "value")? {
        return Err(js.error("TypeError", "Composition metadata must not use accessors"));
    }
    js.get_static(&descriptor, "value")
}

fn array_data<J: Js>(js: J, value: J::Value, maximum: J::Value) -> JsResult<J> {
    if !js.is_array(&value)? {
        return Err(js.error("TypeError", "Expected a composition data array"));
    }
    let length = own_data(js, value.clone(), js.string("length"), true)?;
    let length = capability_data::array_length(
        js.numeric(&length).unwrap_or(f64::NAN),
        js.numeric(&maximum).unwrap_or(f64::NAN),
    )
    .map_err(|error| sync_policy::default_fault(js, error))?;
    let mut values = Vec::new();
    let mut index = 0_u64;
    while (index as f64) < length {
        values.push(own_data(js, value.clone(), js.string(&index.to_string()), true)?);
        index += 1;
    }
    leaf_effect::freeze(js, js.array(&values)?)
}

fn signal<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) || js.is_instance(&value, &js.global_value("AbortSignal")?)? {
        Ok(value)
    } else {
        Err(js.error("TypeError", "Invalid AbortSignal"))
    }
}

fn capture<J: Js>(js: J, receiver: J::Value, key: J::Value, optional: bool) -> JsResult<J> {
    let method = callback::call_sync(js, "captureCapabilityMethod", || {
        js.call_static(&js.global_value("Reflect")?, "get", &[receiver.clone(), key])
    })?;
    if optional && js.is_undefined(&method) {
        return Ok(method);
    }
    if js.type_of(&method) != Type::Function {
        let message = if optional {
            "Optional capability method is invalid"
        } else {
            "Required capability method is absent"
        };
        return Err(js.error("TypeError", message));
    }
    let state = js.record_static(&[("receiver", receiver), ("method", method)])?;
    callback::callback_with(js, &state, |js, state, args| {
        callback::call_sync(js, "invokeCapabilityMethod", || {
            js.invoke(
                &js.get_static(&state, "method")?,
                &js.get_static(&state, "receiver")?,
                args,
            )
        })
    })
}
