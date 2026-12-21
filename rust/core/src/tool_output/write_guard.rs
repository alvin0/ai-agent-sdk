//! JSON file write admission and diagnostics over JavaScript UTF-16 strings.

use crate::{io::bridge::policy::Effect, js_json_utf16};
use serde_json::{Value, json};

use super::json_write::{diagnostic_location, scan};

pub fn check(input: &Value, host: &mut Effect<'_>) -> Result<Value, crate::io::bridge::policy::Fault> {
    let path = js_json_utf16::units(input.get("path").and_then(Value::as_str).unwrap_or_default());
    let target = suffix_target(&path);
    if input.get("disabled") == Some(&Value::Bool(true)) || !json_suffix(target) {
        return Ok(Value::Null);
    }
    let content = host("content", Value::Null)?;
    let units = js_json_utf16::units(content.as_str().unwrap_or_default());
    let has_bom = units.first() == Some(&0xfeff);
    let text = units.get(usize::from(has_bom)..).unwrap_or_default();
    if scan(text).is_ok() {
        return Ok(Value::Null);
    }
    let reason = host("syntax", json!(has_bom))?;
    let reason = reason.as_str().unwrap_or_default();
    let offset = reported_offset(reason).unwrap_or(f64::NAN);
    let excerpt = diagnostic_location(&units, has_bom, offset).map_or_else(
        || (1.0, 1.0, String::new()),
        |[line, column, start, end]| {
            (
                line,
                column,
                quote(units.get(unit_index(start)..unit_index(end)).unwrap_or_default()),
            )
        },
    );
    let (line, column, excerpt) = excerpt;
    let target = quote(target.get(..target.len().min(200)).unwrap_or_default());
    let reason = js_json_utf16::truncate(reason, 160);
    Ok(json!(format!(
        "Invalid JSON in {target}: {reason}; line {line}, column {column}. \
         Near: {excerpt}. Fix the JSON and retry; no file was written."
    )))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "diagnostic_location returns indices in the original input"
)]
fn unit_index(index: f64) -> usize {
    index as usize
}

fn separator(unit: u16) -> bool {
    unit == u16::from(b'/') || unit == u16::from(b'\\')
}

fn suffix_target(mut path: &[u16]) -> &[u16] {
    loop {
        match path {
            [before @ .., last] if separator(*last) => path = before,
            [before @ .., prior, 46] if separator(*prior) => path = before,
            _ => break,
        }
    }

    let start = path.iter().rposition(|&unit| separator(unit)).map_or_else(
        || {
            let drive =
                matches!(path, [letter, 58, ..] if u8::try_from(*letter).is_ok_and(|ch| ch.is_ascii_alphabetic()));
            if drive { 2 } else { 0 }
        },
        |offset| offset + 1,
    );
    let rest = path.get(start..).unwrap_or_default();
    let end = rest
        .iter()
        .position(|&unit| unit == u16::from(b':'))
        .unwrap_or(rest.len())
        + start;
    let mut target = path.get(..end).unwrap_or_default();
    while let [head @ .., 32 | 46] = target {
        if head.len() < start {
            break;
        }
        target = head;
    }
    target
}

fn json_suffix(target: &[u16]) -> bool {
    let [.., 46, j, s, o, n] = target else { return false };
    matches!(j, 74 | 106) && matches!(s, 83 | 115 | 383) && matches!(o, 79 | 111) && matches!(n, 78 | 110)
}

fn reported_offset(reason: &str) -> Option<f64> {
    let (_, position) = reason.rsplit_once(" at position ")?;
    let (digits, suffix) = position.split_once(' ').unwrap_or((position, ""));
    if !suffix.is_empty() {
        let (line, column) = suffix
            .strip_prefix("(line ")?
            .strip_suffix(')')?
            .split_once(" column ")?;
        if !decimal(line) || !decimal(column) {
            return None;
        }
    }
    if !decimal(digits) {
        return None;
    }
    digits.parse().ok()
}

fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn quote(units: &[u16]) -> String {
    let encoded = js_json_utf16::from_units(units.iter().copied());
    serde_json::to_string(&encoded).map_or_else(
        |_| String::new(),
        |text| js_json_utf16::decode_with(text, false).replace('\u{e000}', "\u{e000}\u{e000}"),
    )
}
