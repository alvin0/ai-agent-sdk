//! JSON's string grammar permits isolated UTF-16 code units. Keep those units
//! reversible inside serde_json strings, including across adjacent SSE deltas.

use std::borrow::Cow;

pub(crate) const MARKER: char = '\u{e000}';
const UNIT_BASE: u32 = 0xe001;
const HIGH_START: u16 = 0xd800;
const LOW_START: u16 = 0xdc00;
const LOW_END: u16 = 0xdfff;

/// Most text holds no private-use character. Its lead byte settles that with
/// one byte scan, before a full search.
fn marked(text: &str) -> bool {
    text.as_bytes().contains(&0xee) && text.contains(MARKER)
}

pub(crate) fn encode(input: &str) -> Cow<'_, str> {
    // Only unicode escapes and the reserved marker can require rewriting.
    let escaped = input.as_bytes().contains(&b'\\') && input.contains("\\u");
    if !escaped && !marked(input) {
        return Cow::Borrowed(input);
    }
    let mut input = input;
    let mut output = String::with_capacity(input.len());
    let mut in_string = false;
    while let Some(character) = input.chars().next() {
        input = input.get(character.len_utf8()..).unwrap_or_default();
        match character {
            '"' => {
                in_string = !in_string;
                output.push(character);
            }
            '\\' if in_string => input = copy_escape(input, &mut output),
            MARKER if in_string => output.extend([MARKER, MARKER]),
            _ => output.push(character),
        }
    }
    Cow::Owned(output)
}

fn copy_escape<'a>(input: &'a str, output: &mut String) -> &'a str {
    if let Some((unit, rest)) = unicode_escape(input) {
        if (HIGH_START..LOW_START).contains(&unit)
            && let Some(low) = rest.strip_prefix('\\').and_then(unicode_escape)
            && (LOW_START..=LOW_END).contains(&low.0)
        {
            let width = input.len() - low.1.len();
            output.push('\\');
            output.push_str(input.get(..width).unwrap_or_default());
            return low.1;
        }
        if (HIGH_START..=LOW_END).contains(&unit) {
            if let Some(encoded) = char::from_u32(UNIT_BASE + u32::from(unit - HIGH_START)) {
                output.extend([MARKER, encoded]);
            }
            return rest;
        }
        if u32::from(unit) == u32::from(MARKER) {
            output.extend([MARKER, MARKER]);
            return rest;
        }
    }
    output.push('\\');
    if let Some(next) = input.chars().next() {
        output.push(next);
        return input.get(next.len_utf8()..).unwrap_or_default();
    }
    input
}

fn unicode_escape(input: &str) -> Option<(u16, &str)> {
    let digits = input.strip_prefix('u')?;
    let (hex, rest) = digits.split_at_checked(4)?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some((u16::from_str_radix(hex, 16).ok()?, rest))
}

/// Read JSON of the host. The task that gets the value restores isolated units in what it sends back.
pub(crate) fn from_host<T: serde::de::DeserializeOwned>(input: &str) -> serde_json::Result<T> {
    serde_json::from_str(&encode(input))
}

pub(crate) fn decode(output: String) -> String {
    decode_with(output, false)
}

pub(crate) fn decode_with(output: String, join_surrogates: bool) -> String {
    decode_impl(output, join_surrogates, false)
}

/// Escape isolated units in a JSON document that will itself become a JSON string.
pub(crate) fn escape_embedded_json(output: String) -> String {
    decode_impl(output, false, true)
}

fn decode_impl(output: String, join_surrogates: bool, preserve_markers: bool) -> String {
    let escaped_marker = if preserve_markers {
        "\u{e000}\u{e000}"
    } else {
        "\u{e000}"
    };
    if !marked(&output) {
        return output;
    }
    let mut decoded = String::with_capacity(output.len());
    let mut chars = output.chars().peekable();
    while let Some(character) = chars.next() {
        if character == MARKER
            && let Some(next) = chars.peek().copied()
        {
            if next == MARKER {
                chars.next();
                decoded.push_str(escaped_marker);
                continue;
            }
            let point = u32::from(next);
            if (UNIT_BASE..UNIT_BASE + 2048).contains(&point) {
                chars.next();
                let unit = point - UNIT_BASE + u32::from(HIGH_START);
                write_unit(&mut decoded, &mut chars, unit, join_surrogates);
                continue;
            }
        }
        decoded.push(character);
    }
    decoded
}

fn write_unit(
    decoded: &mut String,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    unit: u32,
    join_surrogates: bool,
) {
    use std::fmt::Write as _;
    if join_surrogates && let Some(character) = join_pair(unit, chars) {
        decoded.push(character);
    } else {
        let _ = write!(decoded, "\\u{unit:04x}");
    }
}

fn join_pair(high: u32, chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<char> {
    if !(u32::from(HIGH_START)..u32::from(LOW_START)).contains(&high) {
        return None;
    }
    let mut rest = chars.clone();
    let (Some(MARKER), Some(low)) = (rest.next(), rest.next()) else {
        return None;
    };
    let low = u32::from(low);
    if !(UNIT_BASE + 1024..UNIT_BASE + 2048).contains(&low) {
        return None;
    }
    let codepoint = 0x10000 + ((high - u32::from(HIGH_START)) << 10) + low - UNIT_BASE - 1024;
    *chars = rest;
    char::from_u32(codepoint)
}

/// Limit already encoded text to JavaScript's UTF-16 slice length.
pub(crate) fn truncate(text: &str, length: usize) -> String {
    let mut output = String::new();
    let mut units = 0;
    let mut chars = text.chars();
    while units < length {
        let Some(character) = chars.next() else { break };
        output.push(character);
        if character == MARKER {
            output.extend(chars.next());
            units += 1;
        } else if character.len_utf16() == 2 && units + 1 == length {
            output.pop();
            let unit = (u32::from(character) - 0x10000) >> 10;
            output.push(MARKER);
            output.extend(char::from_u32(UNIT_BASE + unit));
            break;
        } else {
            units += character.len_utf16();
        }
    }
    output
}

/// Escape literal markers before measuring native text with the shared UTF-16 codec.
pub(crate) fn protect_marker(text: &str) -> String {
    text.replace(MARKER, "\u{e000}\u{e000}")
}

pub(crate) fn text_size(text: &str) -> (usize, usize) {
    let mut chars = text.chars();
    let mut units = 0;
    let mut bytes = 0;
    while let Some(character) = chars.next() {
        if character == MARKER && chars.next().is_some() {
            units += 1;
            bytes += 3;
        } else {
            units += character.len_utf16();
            bytes += character.len_utf8();
        }
    }
    (units, bytes)
}

/// Retrieve the original code units of an encoded JavaScript string.
pub(crate) fn units(text: &str) -> Vec<u16> {
    let mut chars = text.chars().peekable();
    let mut output = Vec::new();
    while let Some(character) = chars.next() {
        if character == MARKER {
            let next = chars.peek().copied();
            if next == Some(MARKER) {
                chars.next();
            } else if let Some(unit) = next
                .map(u32::from)
                .and_then(|code| code.checked_sub(UNIT_BASE))
                .filter(|unit| *unit < 2048)
                .and_then(|unit| u16::try_from(unit).ok())
            {
                chars.next();
                output.push(HIGH_START + unit);
                continue;
            }
        }
        output.extend_from_slice(character.encode_utf16(&mut [0; 2]));
    }
    output
}

pub(crate) fn from_units(units: impl IntoIterator<Item = u16>) -> String {
    let mut text = String::new();
    for decoded in char::decode_utf16(units) {
        match decoded {
            Ok(MARKER) => text.extend([MARKER, MARKER]),
            Ok(character) => text.push(character),
            Err(error) => {
                let unit = error.unpaired_surrogate() - HIGH_START;
                if let Some(encoded) = char::from_u32(UNIT_BASE + u32::from(unit)) {
                    text.extend([MARKER, encoded]);
                }
            }
        }
    }
    text
}
