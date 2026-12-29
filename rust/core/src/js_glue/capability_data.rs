//! Descriptor operations still shared by author and option capture.
use super::{Js, JsResult, Type, callback};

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
