mod snapshot;
use crate::js_glue::{Js, JsResult};
pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    if js.equal(&js.get_static(args, "0")?, &js.string("inject")) {
        use crate::agent_definition::{session_effects, session_options};
        let failure = |err: crate::io::bridge::policy::Fault| js.error(err.name, &err.message);
        session_options::require_open(js.truthy(&js.get_static(args, "2")?)).map_err(failure)?;
        if js.truthy(&js.get_static(args, "3")?) || js.truthy(&js.get_static(args, "4")?) {
            return Err(failure(session_options::unavailable()));
        }
        let input = js.get_static(args, "1")?;
        let kind = if js.type_of(&input) == crate::js_glue::Type::String {
            Some("string")
        } else {
            js.equal(&js.get_static(&input, "role")?, &js.string("user"))
                .then_some("user")
        };
        session_effects::input_action(kind).map_err(failure)?;
        return Ok(js.undefined());
    }
    snapshot::check(js, js.get_static(args, "1")?, args)
}
