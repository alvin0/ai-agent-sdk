use super::{Js, JsResult, Type, callback};

pub(super) fn freeze<J: Js>(js: J, original: J::Value) -> JsResult<J> {
    if js.type_of(&original) != Type::Object {
        return Ok(original);
    }
    let seen = js.new_instance("WeakSet", &[])?;
    let object = js.global_value("Object")?;
    let reflect = js.global_value("Reflect")?;
    let abort_signal = js.global_value("AbortSignal")?;
    crate::leaf::deep_freeze::walk(
        original.clone(),
        |value| {
            let args = std::slice::from_ref(value);
            if js.type_of(value) != Type::Object
                || js.is_instance(value, &abort_signal)?
                || js.truthy(&js.call_static(&seen, "has", args)?)
            {
                return Ok(Vec::new());
            }
            js.call_static(&seen, "add", args)?;
            let keys = callback::call_sync(js, "freeze", || {
                js.call_static(&object, "freeze", args)?;
                js.call_static(&object, "keys", args)
            })?;
            js.elements(&keys)
        },
        |value, key| {
            callback::call_sync(js, "property", || {
                js.call_static(&reflect, "get", &[value.clone(), key])
            })
        },
    )?;
    Ok(original)
}
