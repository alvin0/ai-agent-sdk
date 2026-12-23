mod snapshot;
use crate::js_glue::{Js, JsResult};
pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    if js.equal(&js.get_static(args, "0")?, &js.string("inject")) {
        if js.truthy(&js.get_static(args, "2")?) {
            return Err(js.error("Error", "agent session is closed"));
        }
        if js.truthy(&js.get_static(args, "3")?) || js.truthy(&js.get_static(args, "4")?) {
            return Err(js.error("TypeError", "Invalid agent session configuration"));
        }
        let input = js.get_static(args, "1")?;
        if js.type_of(&input) != crate::js_glue::Type::String
            && !js.equal(&js.get_static(&input, "role")?, &js.string("user"))
        {
            return Err(js.error("TypeError", "agent input message must have role user"));
        }
        return Ok(js.undefined());
    }
    snapshot::check(js, js.get_static(args, "1")?, args)
}
