//! The decision that a user hook returned.
//! It can be an instance of a class with inherited or computed fields, which
//! JSON loses. So read the fields that the engine knows from the value itself.
use super::{Js, JsResult, Type};

/// Read a field as the expression `value.key` does.
pub(super) fn field<J: Js>(js: J, value: &J::Value, key: &'static str) -> JsResult<J> {
    let name = match js.type_of(value) {
        Type::Object | Type::Function => return js.get_static(value, key),
        Type::Undefined => "undefined",
        Type::Null => "null",
        _ => return Ok(js.undefined()),
    };
    let message = format!("Cannot read properties of {name} (reading '{key}')");
    Err(js.error("TypeError", &message))
}
