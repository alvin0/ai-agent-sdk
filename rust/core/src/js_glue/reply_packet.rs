//! The packet for replies that hold values from user code.
//!
//! A callback can return a `BigInt` or an object that contains itself. JSON
//! refuses both, but the engine never reads such a value: it looks at the
//! fields that it knows. So the packet leaves the value out.
use super::{Js, JsResult, Type};

/// The packet reader of the engine refuses a deeper value.
const DEPTH: usize = 128;

/// `args[0]` is a value that `JSON.stringify` refused. With `args[1]` it is a
/// command of a batch: if user code makes it unreadable, the error goes to that
/// callback, and the batch leaves the command out.
pub(super) fn encode<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let [value, refuse] = js.read_slots(args, ["0", "1"])?;
    match readable(js, &object, value.clone(), &mut Vec::new()) {
        Ok(copy) => js.stringify(copy),
        Err(error) if !js.is_undefined(&refuse) => {
            let member = js.get_static(&value, "member")?;
            js.invoke(&refuse, &js.undefined(), &[member, js.caught(error)?])?;
            Ok(js.undefined())
        }
        Err(error) => Err(error),
    }
}

/// Copy the parts that JSON can hold. The path has the objects around the value.
fn readable<J: Js>(js: J, object: &J::Value, value: J::Value, path: &mut Vec<J::Value>) -> JsResult<J> {
    match js.type_of(&value) {
        Type::Function | Type::Other => return Ok(js.undefined()),
        Type::Object => {}
        _ => return Ok(value),
    }
    if path.len() >= DEPTH || path.iter().any(|outer| js.equal(outer, &value)) {
        return Ok(js.undefined());
    }
    path.push(value.clone());
    let copy = members(js, object, &value, path);
    path.pop();
    copy
}

fn members<J: Js>(js: J, object: &J::Value, value: &J::Value, path: &mut Vec<J::Value>) -> JsResult<J> {
    if js.is_array(value)? {
        let mut items = Vec::new();
        for item in js.elements(value)? {
            items.push(readable(js, object, item, path)?);
        }
        return js.array(&items);
    }
    let encode = js.get_static(value, "toJSON")?;
    if js.type_of(&encode) == Type::Function {
        let encoded = js.invoke(&encode, value, &[])?;
        return readable(js, object, encoded, path);
    }
    let copy = js.record_static(&[])?;
    for key in js.elements(&js.call_static(object, "keys", std::slice::from_ref(value))?)? {
        let name = js.text(&key).unwrap_or_default();
        let member = readable(js, object, js.get(value, &name)?, path)?;
        js.define(&copy, &name, &member)?;
    }
    Ok(copy)
}
