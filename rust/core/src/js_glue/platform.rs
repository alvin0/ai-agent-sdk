use super::{Js, JsResult, leaf_effect as effect};
use serde_json::{Value, json};

pub(super) fn timeout<J: Js>(js: J, value: &J::Value, zero: bool) -> JsResult<J, ()> {
    effect::leaf(
        js,
        "timeout",
        &json!({"value": effect::encode(js, value.clone())?, "allowZero": zero}),
        |_, _| Ok(Value::Null),
    )?;
    Ok(())
}
