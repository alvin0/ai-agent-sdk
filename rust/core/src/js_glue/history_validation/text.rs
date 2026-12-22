// Speculative detached text capture must stop at the first shape mismatch.
use super::{Js, JsResult};

pub(super) fn reader<J: Js>(j: J, api: J::Value) -> JsResult<J> {
    let global = j.global()?;
    for (owner, key) in [("Object", "getPrototypeOf"), ("Object", "hasOwn"), ("Array", "isArray")] {
        if !j.equal(
            &j.get_static(&j.get_static(&global, owner)?, key)?,
            &j.get_static(&api, key)?,
        ) {
            return Ok(j.undefined());
        }
    }
    if j.has(&j.get_static(&j.get_static(&global, "Array")?, "prototype")?, "toJSON")? {
        return Ok(j.undefined());
    }
    Ok(api)
}

pub(super) fn fields<J: Js>(j: J, api: &J::Value, row: &J::Value) -> JsResult<J, Option<[J::Value; 3]>> {
    let read = j.get_static(api, "readTextFields")?;
    let fields = j.invoke(&read, &j.undefined(), std::slice::from_ref(row))?;
    if j.is_undefined(&fields) {
        return Ok(None);
    }
    j.read_slots(&fields, ["0", "1", "2"]).map(Some)
}
