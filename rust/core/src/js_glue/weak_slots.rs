//! Owner-keyed host values kept beside SDK objects: an owner binds one value,
//! and unbinding with `undefined` forgets it.

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let owner = js.get_static(args, "1")?;
    let value = js.get_static(args, "2")?;
    let slots = slots(js, &js.get_static(args, "3")?)?;
    match operation.as_str() {
        "bind" if js.is_undefined(&value) => {
            js.call(&slots, "delete", &[owner])?;
            Ok(js.undefined())
        }
        "bind" => {
            js.call(&slots, "set", &[owner, value])?;
            Ok(js.undefined())
        }
        "get" => {
            let bound = js.call(&slots, "get", &[owner])?;
            Ok(if js.nullish(&bound) { value } else { bound })
        }
        _ => Err(js.error("TypeError", "Unknown weak slot operation")),
    }
}

fn slots<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let existing = js.get_static(hooks, "slots")?;
    if !js.is_undefined(&existing) {
        return Ok(existing);
    }
    let created = js.new_instance("WeakMap", &[])?;
    js.set_static(hooks, "slots", &created)?;
    Ok(created)
}
