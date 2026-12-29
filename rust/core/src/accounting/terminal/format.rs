use super::{Data, Projection};
use serde_json::{Map, Value};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidDeliveryData;

impl fmt::Display for InvalidDeliveryData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Observation delivery data is invalid")
    }
}

impl std::error::Error for InvalidDeliveryData {}

/// Prepare a sanitized terminal record and its serialized UTF-8 size.
pub fn prepare_terminal(report: &Value, sources: &Value) -> Result<(Value, f64), InvalidDeliveryData> {
    let (record, bytes) = Projection(Json).terminal(&Some(report.clone()), &Some(sources.clone()))?;
    Ok((record.ok_or(InvalidDeliveryData)?, bytes))
}

#[cfg(feature = "js-glue")]
/// Validate a plain delivery summary with the same projection used for live descriptors.
pub(crate) fn delivery_packet(text: &str) -> Option<String> {
    let value = serde_json::from_str(text).ok()?;
    let record = Projection(Json).delivery(&Some(value)).ok()??;
    serde_json::to_string(&record).ok()
}

pub(crate) fn terminal_errors(
    errors: Vec<Value>,
    calls: Vec<Value>,
    coverage: Value,
    billed: u64,
) -> Result<Value, InvalidDeliveryData> {
    Projection(Json)
        .project_errors(
            errors.into_iter().map(Some).collect(),
            &calls.into_iter().map(Some).collect::<Vec<_>>(),
            (
                &Some(coverage),
                &Some(Value::from(billed)),
                f64::from(super::MAX_ERRORS),
            ),
        )?
        .ok_or(InvalidDeliveryData)
}

/// The public form of a provider error. Its own text stays out of reports.
pub(crate) fn safe_record_error(error: &Value) -> Value {
    let safe = |error: &Value| Projection(Json).safe_error(&Some(error.clone())).ok().flatten();
    safe(error)
        .or_else(|| safe(&serde_json::json!({ "code": error.get("code") })))
        .unwrap_or_default()
}

pub(super) fn bounded(text: &str, max: usize) -> bool {
    fn whitespace(c: char) -> bool {
        matches!(c, '\u{0009}'..='\u{000d}' | ' ' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
            | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    }
    !text.is_empty() && text.len() <= max && text.trim_matches(whitespace) == text
}

pub(super) fn safe_code(text: &str) -> bool {
    let mut bytes = text.bytes();
    text.len() <= 128
        && bytes.next().is_some_and(|b| b.is_ascii_uppercase())
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

pub(super) fn id(text: &str, width: usize) -> bool {
    text.len() == width
        && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && text.bytes().any(|b| b != b'0')
}

pub(super) fn timestamp(text: &str) -> bool {
    fn date(text: &str) -> Option<(i32, u32, u32)> {
        let (year, rest) = if text.starts_with(['+', '-']) {
            text.split_at_checked(7)?
        } else {
            text.split_at_checked(4)?
        };
        let magnitude = year.trim_start_matches(['+', '-']);
        if !magnitude.bytes().all(|b| b.is_ascii_digit()) || year == "-000000" {
            return None;
        }
        let year: i32 = year.parse().ok()?;
        if magnitude.len() != 4 && (0..=9999).contains(&year) {
            return None;
        }
        let rest = rest.strip_prefix('-')?;
        if rest.len() != 5 || rest.as_bytes().get(2) != Some(&b'-') {
            return None;
        }
        Some((year, digits(rest.get(..2)?)?, digits(rest.get(3..5)?)?))
    }
    fn digits(text: &str) -> Option<u32> {
        text.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| text.parse().ok())
            .flatten()
    }
    let Some((date_text, time)) = text.split_once('T') else {
        return false;
    };
    let Some((year, month, day)) = date(date_text) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if !(1..=max_day).contains(&day) || !(-271821..=275760).contains(&year) {
        return false;
    }
    if (year == -271821 && (month, day) < (4, 20))
        || (year == 275760 && ((month, day) > (9, 13) || (month, day) == (9, 13) && time != "00:00:00.000Z"))
    {
        return false;
    }
    let [h1, h2, b':', m1, m2, b':', s1, s2, b'.', f1, f2, f3, b'Z'] = time.as_bytes() else {
        return false;
    };
    let valid =
        |a: u8, b: u8, bound: u8| a.is_ascii_digit() && b.is_ascii_digit() && (a - b'0') * 10 + (b - b'0') <= bound;
    valid(*h1, *h2, 23)
        && valid(*m1, *m2, 59)
        && valid(*s1, *s2, 59)
        && f1.is_ascii_digit()
        && f2.is_ascii_digit()
        && f3.is_ascii_digit()
}

#[derive(Clone, Copy)]
struct Json;

impl Data for Json {
    type Value = Option<Value>;
    type Error = InvalidDeliveryData;

    fn invalid(self) -> Self::Error {
        InvalidDeliveryData
    }
    fn object(self, value: &Self::Value) -> Result<(), Self::Error> {
        if value.as_ref().is_some_and(Value::is_object) {
            Ok(())
        } else {
            Err(self.invalid())
        }
    }
    fn own(self, value: &Self::Value, key: &str, required: bool) -> Result<Self::Value, Self::Error> {
        let found = value.as_ref().and_then(|value| value.get(key)).cloned();
        if required && found.is_none() {
            Err(self.invalid())
        } else {
            Ok(found)
        }
    }
    fn get(self, value: &Self::Value, key: &str) -> Result<Self::Value, Self::Error> {
        self.own(value, key, false)
    }
    fn values(self, value: &Self::Value, limit: u32) -> Result<Vec<Self::Value>, Self::Error> {
        let rows = value.as_ref().and_then(Value::as_array).ok_or(self.invalid())?;
        if u32::try_from(rows.len()).map_or(true, |length| length > limit) {
            return Err(self.invalid());
        }
        Ok(rows.iter().cloned().map(Some).collect())
    }
    fn loose_values(self, value: &Self::Value) -> Result<Vec<Self::Value>, Self::Error> {
        self.values(value, u32::MAX)
    }
    fn record(self, fields: Vec<(&str, Self::Value)>) -> Result<Self::Value, Self::Error> {
        let map: Map<_, _> = fields
            .into_iter()
            .filter_map(|(key, value)| Some((key.into(), value?)))
            .collect();
        Ok(Some(Value::Object(map)))
    }
    fn array(self, values: Vec<Self::Value>) -> Result<Self::Value, Self::Error> {
        Ok(Some(Value::Array(
            values.into_iter().map(|value| value.unwrap_or(Value::Null)).collect(),
        )))
    }
    fn undefined(self, value: &Self::Value) -> bool {
        value.is_none()
    }
    fn nullish(self, value: &Self::Value) -> bool {
        value.as_ref().is_none_or(Value::is_null)
    }
    fn equal(self, left: &Self::Value, right: &Self::Value) -> bool {
        left == right
    }
    fn identity_key(self, value: &Self::Value) -> Result<String, Self::Error> {
        let value = value.as_ref().ok_or(self.invalid())?;
        match value.as_f64() {
            Some(number) => Ok(ryu_js::Buffer::new().format(number).into()),
            None => serde_json::to_string(value).map_err(|_| self.invalid()),
        }
    }
    fn string(self, text: &str) -> Self::Value {
        Some(Value::String(text.into()))
    }
    fn text(self, value: &Self::Value) -> Option<String> {
        value.as_ref()?.as_str().map(str::to_owned)
    }
    fn number(self, value: &Self::Value) -> Option<f64> {
        value.as_ref()?.as_f64()
    }
    fn boolean(self, value: &Self::Value) -> bool {
        value.as_ref().is_some_and(Value::is_boolean)
    }
    fn bytes(self, value: &Self::Value) -> Result<f64, Self::Error> {
        value.as_ref().map_or(Ok(0.0), size)
    }
}

fn size(value: &Value) -> Result<f64, InvalidDeliveryData> {
    fn width(text: &str) -> Result<f64, InvalidDeliveryData> {
        u32::try_from(text.len())
            .map(f64::from)
            .map_err(|_| InvalidDeliveryData)
    }
    fn quoted(text: &str) -> Result<f64, InvalidDeliveryData> {
        width(&serde_json::to_string(text).map_err(|_| InvalidDeliveryData)?)
    }
    match value {
        Value::Number(number) => width(ryu_js::Buffer::new().format(number.as_f64().ok_or(InvalidDeliveryData)?)),
        Value::String(text) => quoted(text),
        Value::Array(rows) => rows
            .iter()
            .try_fold(2.0, |sum, row| Ok(sum + size(row)? + f64::from(sum > 2.0))),
        Value::Object(rows) => rows.iter().try_fold(2.0, |sum, (key, row)| {
            Ok(sum + quoted(key)? + 1.0 + size(row)? + f64::from(sum > 2.0))
        }),
        Value::Bool(true) | Value::Null => Ok(4.0),
        Value::Bool(false) => Ok(5.0),
    }
}
