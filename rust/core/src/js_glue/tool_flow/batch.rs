use super::*;

pub(in crate::js_glue) fn capability<J: Js>(js: J, [value, source, owner]: [J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(&value) {
        let live = js.equal(&source, &js.get_object_static(&owner, "prepared")?);
        js.call_static(&owner, "missing", &[js.boolean(live)])
    } else {
        Ok(value)
    }
}

pub(in crate::js_glue) fn link<J: Js>(js: J, [programs, slot, wait]: [J::Value; 3]) -> JsResult<J> {
    if !js.is_undefined(&programs) {
        let closes = js.get_object_static(&programs, "closes")?;
        if js.truthy(&js.call_static(&closes, "has", std::slice::from_ref(&slot))?) {
            js.call_static(&js.get_object_static(&programs, "deadlines")?, "set", &[slot, wait])?;
        }
    }
    Ok(js.undefined())
}
