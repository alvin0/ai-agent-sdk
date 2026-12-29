use crate::io::bridge::policy::Fault;

pub fn bounded_text(text: Option<&str>, maximum: f64) -> Result<&str, Fault> {
    let Some(text) = text else { return Err(invalid_text()) };
    let (units, bytes) = crate::js_json_utf16::text_size(text);
    if text.is_empty()
        || crate::provider_http::policy::js_trim(text) != text
        || exceeds(units, maximum)
        || exceeds(bytes, maximum)
    {
        return Err(invalid_text());
    }
    Ok(text)
}

fn exceeds(value: usize, maximum: f64) -> bool {
    let size = u32::try_from(value).map_or(f64::INFINITY, f64::from);
    size > maximum
}

fn invalid_text() -> Fault {
    Fault::new("TypeError", "Invalid bounded composition text")
}

pub fn array_length(length: f64, maximum: f64) -> Result<f64, Fault> {
    if length.fract() != 0.0 || !(0.0..=9_007_199_254_740_991.0).contains(&length) || length > maximum {
        return Err(Fault::new("TypeError", "Composition array exceeds its bound"));
    }
    Ok(length)
}

/// Evaluate a bounded host field without retaining the object or its property descriptor.
pub(super) fn check(kind: &str, input: &serde_json::Value) -> Result<serde_json::Value, Fault> {
    let number = |value: &serde_json::Value| {
        value
            .as_f64()
            .or_else(|| value.as_str()?.parse::<f64>().ok())
            .unwrap_or(f64::NAN)
    };
    let maximum = input.get(1).map_or(f64::NAN, number);
    let value = input.get(0);
    if kind == "compositionText" {
        bounded_text(value.and_then(serde_json::Value::as_str), maximum)?;
        return Ok(serde_json::Value::Null);
    }
    Ok(serde_json::json!(array_length(
        value.map_or(f64::NAN, number),
        maximum
    )?))
}
