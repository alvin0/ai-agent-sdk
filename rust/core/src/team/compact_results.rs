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
