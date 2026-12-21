use super::{Js, JsResult, leaf_effect};
use serde_json::{Map, Value};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let identity = js.get_static(args, "1")?;
    render(js, &action, identity)
}

pub(super) fn render<J: Js>(js: J, action: &str, identity: J::Value) -> JsResult<J> {
    let mut fields = Map::new();
    for field in ["product", "version", "url"] {
        let value = js.get_static(&identity, field)?;
        let text = js.call_static(&js.string(""), "concat", &[value])?;
        fields.insert(field.to_owned(), leaf_effect::encode(js, text)?);
    }
    let result = leaf_effect::leaf(js, action, &Value::Object(fields), |_, _| Ok(Value::Null))?;
    leaf_effect::decode(js, &result)
}
