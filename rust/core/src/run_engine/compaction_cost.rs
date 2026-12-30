//! Estimate a Rust-owned prompt using the same cost words as public estimates.
use super::wire::{WireFault, history_width};
use crate::{
    js_json_utf16,
    memory::estimate_context_cost,
    model::{ExtraFields, Message},
};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug)]
pub(super) enum Fault {
    Size,
    InvalidBlock,
    Encoding(WireFault),
}

pub(super) fn measure(
    system: Option<&str>,
    messages: &[std::sync::Arc<Message>],
    schemas: &[crate::model::ToolDefinition],
) -> Result<Vec<f64>, Fault> {
    measure_prompt::<_, true>(system, messages.iter().map(std::sync::Arc::as_ref), schemas)
}

pub(super) fn costs<'a, S: Serialize>(
    system: Option<&str>,
    messages: impl ExactSizeIterator<Item = &'a Message>,
    schemas: &[S],
) -> Result<Vec<f64>, Fault> {
    measure_prompt::<_, false>(system, messages, schemas)
}

// Wire text may encode unpaired UTF-16 units. Native strings always contain literal scalar values.
fn measure_prompt<'a, S: Serialize, const WIRE: bool>(
    system: Option<&str>,
    messages: impl ExactSizeIterator<Item = &'a Message>,
    schemas: &[S],
) -> Result<Vec<f64>, Fault> {
    let mut words = vec![
        system.map_or(Ok(0.0), width::<WIRE>)?,
        count(messages.len())?,
        count(schemas.len())?,
    ];
    for message in messages {
        for block in &message.content {
            block_words::<WIRE>(&block.kind, &block.fields, block, &mut words)?;
        }
        words.push(2.0);
    }
    for schema in schemas {
        words.push(json_width::<WIRE>(schema)?);
    }
    estimate_context_cost(&words).map_err(|_| Fault::InvalidBlock)
}

fn block_words<const WIRE: bool>(
    kind: &str,
    fields: &ExtraFields,
    serialized: &impl Serialize,
    words: &mut Vec<f64>,
) -> Result<(), Fault> {
    let text = |key| fields.get(key).and_then(Value::as_str).map_or(Ok(0.0), width::<WIRE>);
    match kind {
        "text" => words.extend([3.0, text("text")?]),
        "reasoning" => words.extend([
            4.0,
            text("text")?,
            fields.get("providerState").map_or(Ok(0.0), json_width::<WIRE>)?,
        ]),
        "image" => words.extend([5.0, image_detail(fields.get("detail"))?]),
        "document" => words.extend([6.0, fields.get("pages").and_then(Value::as_f64).unwrap_or(0.0)]),
        "tool-call" => words.extend([7.0, text("name")?, text("arguments")?]),
        "tool-result" => nested_words::<WIRE>(fields, words)?,
        "native-tool-call" => words.extend([8.0, json_width::<WIRE>(serialized)?]),
        _ => words.extend([9.0, json_width::<WIRE>(serialized)?]),
    }
    Ok(())
}

fn nested_words<const WIRE: bool>(fields: &ExtraFields, words: &mut Vec<f64>) -> Result<(), Fault> {
    let children = fields
        .get("content")
        .and_then(Value::as_array)
        .ok_or(Fault::InvalidBlock)?;
    words.push(1.0);
    for child in children {
        let fields = child.as_object().ok_or(Fault::InvalidBlock)?;
        let tag = fields.get("type").and_then(Value::as_str).ok_or(Fault::InvalidBlock)?;
        block_words::<WIRE>(tag, fields, child, words)?;
    }
    words.push(2.0);
    Ok(())
}

fn image_detail(value: Option<&Value>) -> Result<f64, Fault> {
    crate::memory::token_cost::image_detail(value.and_then(Value::as_str), value.is_none_or(Value::is_null))
        .ok_or(Fault::InvalidBlock)
}

fn count(length: usize) -> Result<f64, Fault> {
    u32::try_from(length).map(f64::from).map_err(|_| Fault::Size)
}

fn width<const WIRE: bool>(value: &str) -> Result<f64, Fault> {
    if WIRE && value.contains(js_json_utf16::MARKER) {
        count(js_json_utf16::units(value).len())
    } else {
        count(value.encode_utf16().count())
    }
}

fn json_width<const WIRE: bool>(value: &impl Serialize) -> Result<f64, Fault> {
    let (units, _) = if WIRE {
        history_width(value)
    } else {
        serde_json::to_string(value)
            .map(|text| super::wire::encoded_width(&text))
            .map_err(WireFault::Output)
    }
    .map_err(Fault::Encoding)?;
    count(units)
}

#[cfg(test)]
mod tests {
    use super::measure;
    use crate::model::Message;
    use serde_json::json;

    #[test]
    fn matches_the_wire_estimator_for_nested_results_and_utf16() -> Result<(), Box<dyn std::error::Error>> {
        let message: std::sync::Arc<Message> = serde_json::from_value(json!({
            "role":"user",
            "content":[{"type":"tool-result","content":[{"type":"text","text":"abc😀"}]}]
        }))?;
        assert_eq!(
            measure(Some("abcd"), std::slice::from_ref(&message), &[]).ok(),
            Some(vec![25.0, 16.0])
        );
        Ok(())
    }
}
