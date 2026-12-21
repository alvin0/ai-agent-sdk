use crate::js_glue::{Js, JsResult};

pub(super) fn restore<J: Js>(js: J, [fault, plain_without_code, _]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let message = js.get_static(&fault, "message")?;
    let code = js.get_static(&fault, "code")?;
    if js.truthy(&plain_without_code) && js.is_undefined(&code) {
        return js.new_instance("Error", &[message]);
    }
    js.construct(&js.get_static(hooks, "ModelError")?, &[message, code])
}
