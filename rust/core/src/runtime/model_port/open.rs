//! The host supplies identity draws in their original sampling order. Only
//! local spans have a span draw. Extension callbacks choose their own spans.
use crate::leaf::identifier::random_draw;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Opening {
    mode: Option<String>,
    model_draw: Option<String>,
    local: Option<Local>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Local {
    trace: Option<String>,
    trace_draw: Option<String>,
    span_draw: String,
}

fn identifier(raw: &str, width: usize) -> Option<String> {
    random_draw(raw, "hex", 1).filter(|value| value.len() == width)
}

impl Local {
    fn span(self) -> Option<Value> {
        let trace = match (self.trace, self.trace_draw) {
            (Some(id), None) => id,
            (None, Some(raw)) => identifier(&raw, 32)?,
            _ => return None,
        };
        let span = identifier(&self.span_draw, 16)?;
        let header = crate::observation::traceparent(&trace, &span);
        Some(json!({"traceId":trace, "spanId":span, "traceparent":header}))
    }
}

pub(super) fn packet(input: &str) -> Option<String> {
    let facts: Opening = serde_json::from_str(input).ok()?;
    let mut output = super::plan(facts.mode.as_deref().unwrap_or_default());
    let fields = output.as_object_mut()?;
    if let Some(draw) = facts.model_draw {
        fields.insert("modelCallId".into(), identifier(&draw, 32)?.into());
    }
    if let Some(local) = facts.local {
        fields.insert("span".into(), local.span()?);
        fields.insert("disabled".into(), crate::observation::disabled_delivery());
    }
    Some(output.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_with_the_supplied_trace_and_rejects_incomplete_draws() {
        let mut input = json!({"mode":"operational", "modelDraw":"M".repeat(16),
            "local":{"trace":"a".repeat(32), "spanDraw":"ÿ".repeat(8)}});
        let result = packet(&input.to_string()).and_then(|s| serde_json::from_str::<Value>(&s).ok());
        assert_eq!(
            result.as_ref().and_then(|v| v.pointer("/span/traceparent")),
            Some(&json!(format!("00-{}-{}-01", "a".repeat(32), "f".repeat(16))))
        );
        assert_eq!(
            result.as_ref().and_then(|v| v.get("modelCallId")),
            Some(&json!("4d".repeat(16)))
        );
        for draw in ["x".repeat(7), "x".repeat(16), "\0".repeat(8)] {
            if let Some(value) = input.pointer_mut("/local/spanDraw") {
                *value = draw.into();
            }
            assert!(packet(&input.to_string()).is_none());
        }
    }
}
