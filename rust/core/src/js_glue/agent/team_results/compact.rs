use super::{Js, JsResult};
use crate::team::compact_results;
use serde_json::Value;

pub(super) fn fields<J: Js>(js: J, outcome: &J::Value, maximum: f64) -> JsResult<J> {
    compact_results::compact(maximum, |budget| {
        let budget = budget.to_string().parse().unwrap_or(usize::MAX);
        let text = js.get(outcome, "text")?;
        let text = if js.nullish(&text) { js.string("") } else { text };
        let fields = js.record(&[("text", shorten(js, text, budget)?)])?;
        if js.equal(&js.get(outcome, "kind")?, &js.string("failed")) {
            js.define(&fields, "error", &shorten(js, js.get(outcome, "message")?, budget)?)?;
        }
        if !js.is_undefined(&js.get(outcome, "structured")?) {
            let structured = js.get(outcome, "structured")?;
            let serialized = stringify(js, structured.clone())?;
            if compact_results::fits(serialized.as_str().unwrap_or_default(), budget) {
                js.define(&fields, "structured", &structured)?;
            } else {
                js.define(&fields, "structuredTruncated", &js.boolean(true))?;
                js.define(&fields, "structuredPreview", &shorten_value(js, &serialized, budget)?)?;
            }
        }
        let serialized = stringify(js, fields.clone())?;
        let size = crate::js_json_utf16::text_size(serialized.as_str().unwrap_or_default()).1;
        Ok((fields, size))
    })
}

fn shorten<J: Js>(js: J, text: J::Value, budget: usize) -> JsResult<J> {
    let encoded = super::super::managed_scheduling::encode(js, text)?;
    shorten_value(js, &encoded, budget)
}

fn shorten_value<J: Js>(js: J, text: &Value, budget: usize) -> JsResult<J> {
    super::super::managed_scheduling::decode(js, &Value::String(compact_results::shorten(text, budget)))
}

fn stringify<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    super::super::managed_scheduling::encode(js, js.call(&js.global_value("JSON")?, "stringify", &[value])?)
}
