use super::{Js, JsResult, leaf_effect};
use serde_json::Value;

pub(super) fn equal<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let left = js.get_static(args, "0")?;
    let right = js.get_static(args, "1")?;
    let result = leaf_effect::leaf(js, "callConfigEquals", &Value::Null, |kind, field| {
        let key = field.as_str().unwrap_or_default();
        let left = js.get(&left, key)?;
        let right = js.get(&right, key)?;
        let equal = if kind == "scalar" {
            js.equal(&left, &right)
        } else {
            same_list(js, left, right)?
        };
        Ok(Value::Bool(equal))
    })?;
    leaf_effect::decode(js, &result)
}

fn same_list<J: Js>(js: J, left: J::Value, right: J::Value) -> JsResult<J, bool> {
    if js.is_undefined(&left) || js.is_undefined(&right) {
        return Ok(js.equal(&left, &right));
    }
    if !js.equal(&js.get_static(&left, "length")?, &js.get_static(&right, "length")?) {
        return Ok(false);
    }
    let compare = js.function(move |[value, index, _]| {
        let target = js.call_static(&js.global_value("Reflect")?, "get", &[right.clone(), index])?;
        Ok(js.boolean(js.equal(&value, &target)))
    })?;
    Ok(js.truthy(&js.call_static(&left, "every", &[compare])?))
}
