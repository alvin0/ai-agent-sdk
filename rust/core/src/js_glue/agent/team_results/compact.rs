use super::super::managed_scheduling::{decode, encode};
use super::{Js, JsResult};
use crate::team::compact_results;
use serde_json::Value;

pub(super) fn fields<J: Js>(js: J, outcome: &J::Value, maximum: f64) -> JsResult<J> {
    compact_results::compact(maximum, |budget| {
        let budget = budget.to_string().parse().unwrap_or(usize::MAX);
        let text = js.get(outcome, "text")?;
        let text = (!js.nullish(&text)).then(|| encode(js, text)).transpose()?;
        let error = compact_results::failure(js.equal(&js.get(outcome, "kind")?, &js.string("failed")), || {
            encode(js, js.get(outcome, "message")?)
        })?;
        let data = (!js.is_undefined(&js.get(outcome, "structured")?))
            .then(|| {
                let value = js.get(outcome, "structured")?;
                stringify(js, value.clone()).map(|encoded| (value, encoded))
            })
            .transpose()?;
        let plan = compact_results::project(
            text.as_ref().and_then(Value::as_str),
            error.as_ref().map(|x| x.as_str().unwrap_or_default()),
            data.as_ref()
                .map(|(slot, encoded)| (slot, encoded.as_str().unwrap_or_default())),
            budget,
        );
        let fields = js.record(&[("text", decode(js, &Value::String(plan.text))?)])?;
        if let Some(error) = plan.error {
            js.define(&fields, "error", &decode(js, &Value::String(error))?)?;
        }
        if let Some(value) = plan.structured {
            js.define(&fields, "structured", value)?;
        }
        if let Some(clipped) = plan.structured_truncated {
            js.define(&fields, "structuredTruncated", &js.boolean(clipped))?;
        }
        if let Some(text) = plan.structured_preview {
            js.define(&fields, "structuredPreview", &decode(js, &Value::String(text))?)?;
        }
        let serialized = stringify(js, fields.clone())?;
        let size = crate::js_json_utf16::text_size(serialized.as_str().unwrap_or_default()).1;
        Ok((fields, size))
    })
}

fn stringify<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    super::super::managed_scheduling::encode(js, js.call(&js.global_value("JSON")?, "stringify", &[value])?)
}
