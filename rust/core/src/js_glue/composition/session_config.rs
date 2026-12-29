use crate::js_glue::{Js, JsResult};

pub(super) fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

pub(super) fn set_defined<J: Js>(js: J, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.define(target, key, &value)?;
    }
    Ok(())
}

pub(super) fn copy_defined<J: Js>(js: J, target: &J::Value, source: &J::Value, keys: &[&str]) -> JsResult<J, ()> {
    js.copy_defined(target, source, keys)
}
