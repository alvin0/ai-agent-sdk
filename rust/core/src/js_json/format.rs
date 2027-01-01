//! Canonical wire JSON used by the built-in protocols.
use serde_json::{Number, Value};

pub(crate) fn js_number(number: &Number) -> String {
    number
        .as_f64()
        .map_or_else(|| "null".into(), |number| ryu_js::Buffer::new().format(number).into())
}

pub(crate) fn write_value(value: &Value, output: &mut String, format_number: fn(&Number) -> String) {
    write_with(value, output, format_number, &mut |_| None)
}

/// Only a previously validated JSON value may bypass string escaping.
pub(crate) fn write_with<'a>(
    value: &Value,
    output: &mut String,
    format_number: fn(&Number) -> String,
    raw: &mut impl FnMut(&Value) -> Option<&'a serde_json::value::RawValue>,
) {
    if let Some(token) = raw(value) {
        output.push_str(token.get());
        return;
    }
    match value {
        Value::Object(fields) => {
            // ECMAScript enumerates array-index names before other string keys.
            output.push('{');
            if fields.keys().any(|key| array_index(key).is_some()) {
                let mut ordered = fields.iter().collect::<Vec<_>>();
                ordered.sort_by_key(|(key, _)| array_index(key).unwrap_or(u32::MAX));
                write_fields(ordered.into_iter(), output, format_number, raw);
            } else {
                write_fields(fields.iter(), output, format_number, raw);
            }
            output.push('}');
        }
        Value::Array(values) => {
            output.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_with(value, output, format_number, raw);
            }
            output.push(']');
        }
        Value::Number(number) => output.push_str(&format_number(number)),
        Value::String(value) => write_string(value, output),
        Value::Null => output.push_str("null"),
        Value::Bool(true) => output.push_str("true"),
        Value::Bool(false) => output.push_str("false"),
    }
}

fn write_fields<'a, 'raw>(
    fields: impl Iterator<Item = (&'a String, &'a Value)>,
    output: &mut String,
    format_number: fn(&Number) -> String,
    raw: &mut impl FnMut(&Value) -> Option<&'raw serde_json::value::RawValue>,
) {
    for (index, (key, value)) in fields.enumerate() {
        if index > 0 {
            output.push(',');
        }
        write_string(key, output);
        output.push(':');
        write_with(value, output, format_number, raw);
    }
}

pub(crate) fn write_string(text: &str, output: &mut String) {
    output.push('"');
    let mut start = 0;
    let (words, tail) = text.as_bytes().as_chunks::<8>();
    for (word, bytes) in words.iter().enumerate() {
        if might_escape(u64::from_ne_bytes(*bytes)) {
            escape_bytes(text, (bytes, word * 8), &mut start, output);
        }
    }
    escape_bytes(text, (tail, words.len() * 8), &mut start, output);
    output.push_str(text.split_at(start).1);
    output.push('"');
}

// Screen full words for control bytes, quotes or backslashes. A borrow into a
// neighboring byte can flag another byte, so the slow path checks exact values.
fn might_escape(word: u64) -> bool {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    const ONE: u64 = 0x0101_0101_0101_0101;
    let below = |value: u64, limit| value.wrapping_sub(limit) & !value & HIGH != 0;
    below(word, 0x2020_2020_2020_2020)
        || below(word ^ 0x2222_2222_2222_2222, ONE)
        || below(word ^ 0x5c5c_5c5c_5c5c_5c5c, ONE)
}

fn escape_bytes(text: &str, (bytes, offset): (&[u8], usize), start: &mut usize, output: &mut String) {
    for (index, byte) in bytes.iter().copied().enumerate() {
        let escaped = match byte {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            0x08 => "\\b",
            0x0c => "\\f",
            0..32 => "",
            _ => continue,
        };
        let end = offset + index;
        // Every matched byte is ASCII, so the offsets are UTF-8 boundaries.
        output.push_str(text.split_at(*start).1.split_at(end - *start).0);
        if escaped.is_empty() {
            output.push_str("\\u00");
            output.extend([hex_digit(byte >> 4), hex_digit(byte & 0x0f)]);
        } else {
            output.push_str(escaped);
        }
        *start = end + 1;
    }
}

fn hex_digit(value: u8) -> char {
    char::from(if value < 10 { b'0' + value } else { b'a' + (value - 10) })
}

pub(crate) fn array_index(key: &str) -> Option<u32> {
    if key == "0" || key.starts_with(|c: char| matches!(c, '1'..='9')) && key.bytes().all(|b| b.is_ascii_digit()) {
        key.parse().ok().filter(|&index| index != u32::MAX)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Value, write_string, write_value};
    use serde_json::json;

    #[test]
    fn writes_strings_like_serde_json_at_every_ascii_escape_boundary() {
        for character in (0_u8..=127).map(char::from) {
            for prefix in 0..16 {
                let text = format!("{}🧪{character}é{character}\u{e000}ABCDEFGH", "x".repeat(prefix));
                let mut actual = String::new();
                write_string(&text, &mut actual);
                assert_eq!(actual, json!(text).to_string());
            }
        }
    }

    #[test]
    fn orders_only_ecmascript_array_indexes_ahead_of_other_keys() {
        let value = json!({
            "ordinary": {"z": true, "02": false, "1": null},
            "4294967295": null, "12": [], "0": "é", "01": 2, "4294967294": {}, "6": {}
        });
        let mut actual = String::new();
        write_value(&value, &mut actual, ToString::to_string);
        assert_eq!(
            actual,
            concat!(
                r#"{"0":"é","6":{},"12":[],"4294967294":{},"ordinary":{"1":null,"z":true,"02":false},"#,
                r#""4294967295":null,"01":2}"#,
            ),
        );
        assert_eq!(serde_json::from_str::<Value>(&actual).ok(), Some(value));
    }
}
