use super::{Js, JsResult, Type, leaf_effect};
use serde_json::Value;

pub(super) fn is_native<J: Js>(js: J, tool: J::Value) -> JsResult<J> {
    let result = leaf_effect::leaf(js, "isNativeToolSchema", &Value::Null, |kind, _| {
        if kind == "hasType" {
            Ok(Value::Bool(js.has(&tool, "type")?))
        } else {
            let tag = js.get_static(&tool, "type")?;
            if js.type_of(&tag) == Type::String {
                leaf_effect::encode(js, tag)
            } else {
                Ok(Value::Null)
            }
        }
    })?;
    leaf_effect::decode(js, &result)
}
