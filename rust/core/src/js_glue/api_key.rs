use super::{Js, JsResult, leaf_effect};
use crate::leaf::{api_key, error_codes};
use serde_json::Value;

pub(super) fn require<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = leaf_effect::encode(js, js.get_static(args, "0")?)?;
    let verdict = leaf_effect::leaf(js, "normalizeApiKey", &input, |_, _| Ok(Value::Null))?;
    if let Some(value) = verdict.get("value") {
        return leaf_effect::decode(js, value);
    }

    let reason = verdict.get("reason").and_then(Value::as_str).unwrap_or_default();
    let show = |index| -> JsResult<J> { js.global_call("String", &[js.get_static(args, index)?]) };
    let provider = show("1")?;
    let reference = show("2")?;
    let message = api_key::refusal(
        reason,
        &js.text(&provider).unwrap_or_default(),
        &js.text(&reference).unwrap_or_default(),
    );
    let class = js.get_static(args, "3")?;
    let error = js.construct(
        &class,
        &[js.string(&message), js.string(error_codes::INVALID_CREDENTIAL)],
    )?;
    Err(js.throw(error))
}
