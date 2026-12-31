//! Shared size limits for compact worker receipts.

use super::surface_model::reports::truncate;
use serde_json::Value;

/// Default per-member budget for a delivery or join.
pub fn budget(members: f64) -> f64 {
    ((46_080.0 / members.max(1.0)).floor() - 256.0).clamp(256.0, 8192.0)
}

/// Rebuild fields at a smaller budget until their serialized representation fits.
pub fn compact<T, E>(maximum: f64, mut fields: impl FnMut(f64) -> Result<(T, usize), E>) -> Result<T, E> {
    let mut size = (maximum - 32.0).clamp(4.0, 6144.0);
    let limit = maximum.to_string().parse::<usize>().unwrap_or(usize::MAX);
    loop {
        let (output, bytes) = fields(size)?;
        if bytes <= limit || size <= 4.0 {
            return Ok(output);
        }
        size = (size * 0.75).floor().max(4.0);
    }
}

pub fn fits(text: &str, maximum: usize) -> bool {
    crate::js_json_utf16::text_size(text).1 <= maximum
}

/// Text accepted by the existing report tools, including escaped UTF-16 units.
pub fn shorten(text: &Value, maximum: usize) -> String {
    shorten_text(text.as_str().unwrap_or_default(), maximum)
}

pub(super) fn shorten_text(text: &str, maximum: usize) -> String {
    truncate(text, maximum)
}

use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Fields<T> {
    pub(crate) text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) structured: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) structured_truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) structured_preview: Option<String>,
}

pub(crate) fn preview(serialized: &str, budget: usize) -> Option<String> {
    (!fits(serialized, budget)).then(|| shorten_text(serialized, budget))
}

pub(crate) fn project<T>(
    text: Option<&str>,
    error: Option<&str>,
    structured: Option<(T, &str)>,
    budget: usize,
) -> Fields<T> {
    let clipped = structured.as_ref().and_then(|(_, value)| preview(value, budget));
    Fields {
        text: shorten_text(text.unwrap_or_default(), budget),
        error: error.map(|value| shorten_text(value, budget)),
        structured: structured.filter(|_| clipped.is_none()).map(|(value, _)| value),
        structured_truncated: clipped.as_ref().map(|_| true),
        structured_preview: clipped,
    }
}

#[cfg(feature = "js-glue")]
pub(crate) fn failure<T, E>(failed: bool, read: impl FnOnce() -> Result<T, E>) -> Result<Option<T>, E> {
    failed.then(read).transpose()
}
