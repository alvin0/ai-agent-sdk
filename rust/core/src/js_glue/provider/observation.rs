use super::values::{js_value, json_value, policy};
use crate::js_glue::{Js, JsResult, promise::promise};
use serde_json::Value;

pub(super) fn observe<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let task = js.get_static(&args, "4")?;
        let start = js.call_static(&hooks, "captureOperation", &[js.get_static(&args, "0")?])?;
        if js.is_undefined(&start) {
            return scope.wait_result(js.invoke(&task, &js.undefined(), &[])).await;
        }
        let input = json_value(
            js,
            js.array(&[
                js.null(),
                js.get_static(&args, "1")?,
                js.get_static(&args, "2")?,
                js.get_static(&args, "3")?,
            ])?,
        )?;
        let record = policy((js, &hooks), "operationRecord", &input, |_, _| Ok(Value::Null))?;
        let end = js.invoke(&start, &js.undefined(), &[js_value(js, &record)?])?;
        match scope.wait_result(js.invoke(&task, &js.undefined(), &[])).await {
            Ok(value) => {
                js.invoke(&end, &js.undefined(), &[js.string("success")])?;
                Ok(value)
            }
            Err(error) => {
                let original = js.caught(error)?;
                js.invoke(&end, &js.undefined(), &[js.string("error"), original.clone()])?;
                Err(js.throw(original))
            }
        }
    })
}
