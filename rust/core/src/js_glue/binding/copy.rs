//! Own-field copies that follow the rules of an object spread.
use super::{Js, JsResult};

pub(super) fn spread<J: Js>(js: J, target: &J::Value, source: J::Value) -> JsResult<J, ()> {
    if js.nullish(&source) {
        return Ok(());
    }
    // Targets are SDK-owned records. Let the host enumerate and read the source
    // in one operation, preserving symbols and defining "__proto__" as data.
    let object = js.global_value("Object")?;
    let copy = js.call(&object, "create", &[js.null()])?;
    js.call(&object, "assign", &[copy.clone(), source])?;
    let descriptors = js.call(&object, "getOwnPropertyDescriptors", &[copy])?;
    js.call(&object, "defineProperties", &[target.clone(), descriptors])?;
    Ok(())
}

pub(super) fn except<J: Js>(js: J, target: &J::Value, source: &J::Value, keys: &[&str]) -> JsResult<J, ()> {
    if js.nullish(source) {
        return Ok(());
    }
    let object = js.global_value("Object")?;
    let source = js.invoke(&object, &js.undefined(), std::slice::from_ref(source))?;
    let reflect = js.global_value("Reflect")?;
    let names = js.call(&reflect, "ownKeys", std::slice::from_ref(&source))?;
    for name in js.elements(&names)? {
        if js.text(&name).is_some_and(|key| keys.contains(&key.as_str())) {
            continue;
        }
        let desc = js.call(&object, "getOwnPropertyDescriptor", &[source.clone(), name.clone()])?;
        if js.truthy(&js.opt_get(&desc, "enumerable")?) {
            let value = js.call(&reflect, "get", &[source.clone(), name.clone()])?;
            let property = js.record(&[
                ("value", value),
                ("writable", js.boolean(true)),
                ("enumerable", js.boolean(true)),
                ("configurable", js.boolean(true)),
            ])?;
            js.call(&object, "defineProperty", &[target.clone(), name, property])?;
        }
    }
    Ok(())
}
