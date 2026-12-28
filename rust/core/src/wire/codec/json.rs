use crate::js_json::write_value;
use serde_json::Value;

/// Write wire values in the same key order and number format as
/// JSON.stringify, escaping isolated UTF-16 units on the way back to the host.
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub fn stringify(value: &Value) -> String {
    stringify_with(value, false, number_text)
}

/// Keep the success envelope while matching the bytes of the public
/// request object after JSON.stringify.
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(in crate::wire) fn body_envelope(value: &Value) -> String {
    let mut output = String::from(r#"{"value":"#);
    write_value(value, &mut output, crate::js_json::js_number);
    output.push('}');
    super::utf16::decode_with(output, true)
}

#[cfg(feature = "decision")]
pub(crate) fn stringify_decision(value: &Value) -> String {
    let mut output = String::new();
    write_value(value, &mut output, crate::js_json::js_number);
    output
}

#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
pub(in crate::wire) fn stringify_with(
    value: &Value,
    join_surrogates: bool,
    format_number: fn(&serde_json::Number) -> String,
) -> String {
    let mut json = String::new();
    write_value(value, &mut json, format_number);
    super::utf16::decode_with(json, join_surrogates)
}

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(in crate::wire) fn number_text(number: &serde_json::Number) -> String {
    let Some(number) = number.as_f64() else {
        return "null".into();
    };
    if !number.is_finite() {
        return "null".into();
    }
    if number == 0.0 {
        return "0".into();
    }
    if (1e-6..1e21).contains(&number.abs()) {
        return number.to_string();
    }
    let formatted = format!("{number:e}");
    match formatted.split_once('e') {
        Some((mantissa, exponent)) if !exponent.starts_with('-') => format!("{mantissa}e+{exponent}"),
        _ => formatted,
    }
}
