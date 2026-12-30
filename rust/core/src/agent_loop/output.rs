use super::call;
use crate::{
    io::{AbortSignal, Host},
    js_json_utf16::{from_units, units},
    tool::result,
    tool_output::tool_text_window,
};
use serde_json::{Value, json};

pub async fn bound(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    bound_with(&WirePort { host, signal }, input).await
}

struct WirePort<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

pub(crate) trait Port {
    type Error;
    async fn measure(&self) -> Result<Value, Self::Error>;
    async fn inputs(&self) -> Result<Value, Self::Error>;
    async fn spill(&self, text: &str) -> Result<Value, Self::Error>;
}

impl<H: Host> Port for WirePort<'_, H> {
    type Error = Value;

    async fn measure(&self) -> Result<Value, Value> {
        call(self.host, "measure", Value::Null, self.signal).await
    }

    async fn inputs(&self) -> Result<Value, Value> {
        call(self.host, "texts", Value::Null, self.signal).await
    }

    async fn spill(&self, text: &str) -> Result<Value, Value> {
        call(self.host, "spill", json!(text), self.signal).await
    }
}

pub(crate) async fn bound_with<P: Port>(port: &P, input: &Value) -> Result<Value, P::Error> {
    let budget = result::budget(input);
    if budget.is_null() {
        return Ok(Value::Null);
    }
    let limits = port.measure().await?;
    let plan = result::overflow(&json!({
        "budget": budget, "tokens": limits.get("tokens"), "policy": input.get("policy"), "store": input.get("store"),
    }));
    if plan.is_null() {
        return Ok(Value::Null);
    }
    let blocks = port.inputs().await?;
    let texts = blocks
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if texts.is_empty() {
        return Ok(Value::Null);
    }
    let full = texts.join("\n");
    let budget_label = label(&budget);
    if plan.get("spill").is_some_and(|value| value == true)
        && let Ok(record) = port.spill(&full).await
    {
        let (text, _) = shorten(&full, plan.get("previewBudget").unwrap_or(&Value::Null));
        let notice = result::overflow_notice(&json!({
            "budget": budget_label, "bytes": record.get("label"), "retrieval": record.get("retrieval"),
        }));
        return Ok(json!({
            "text": text + notice.as_str().unwrap_or_default(),
            "meta": { "outputSpilled": {
                "locator": record.get("locator"), "bytes": record.get("bytes"), "estimatedTokens": limits.get("tokens"),
            }},
        }));
    }
    let (text, original) = shorten(&full, &budget);
    let notice = result::overflow_notice(&json!({ "budget": budget_label, "original": original.to_string() }));
    Ok(json!({
        "text": text + notice.as_str().unwrap_or_default(),
        "meta": { "outputTruncated": { "estimatedTokens": original, "budget": budget }},
    }))
}

fn label(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.as_f64().unwrap_or_default().to_string(), str::to_owned)
}

fn shorten(text: &str, budget: &Value) -> (String, u32) {
    shorten_to(text, label(budget).parse().unwrap_or(f64::NAN))
}

pub(crate) fn shorten_to(text: &str, maximum: f64) -> (String, u32) {
    shorten_units(text, &units(text), maximum, |input| from_units(input.iter().copied()))
}

pub(crate) fn truncate_text(text: &str, limit: u32) -> (String, u32) {
    let units: Vec<_> = text.encode_utf16().collect();
    shorten_units(text, &units, f64::from(limit), String::from_utf16_lossy)
}

fn shorten_units(text: &str, units: &[u16], maximum: f64, decode: impl Fn(&[u16]) -> String) -> (String, u32) {
    let length = u32::try_from(units.len()).unwrap_or(u32::MAX);
    let original = result::estimate_tokens(length);
    let Some(window) = tool_text_window(units, maximum) else {
        return (text.to_owned(), original);
    };
    let head = usize::try_from(window.head_end).unwrap_or_default();
    let tail = usize::try_from(window.tail_start).unwrap_or(units.len());
    let omitted = f64::from(original) - maximum;
    let output = decode(units.get(..head).unwrap_or_default())
        + &result::omission_marker(&omitted.to_string())
        + &decode(units.get(tail..).unwrap_or_default());
    (output, original)
}
