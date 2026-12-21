/// Translate parser locations to the UTF-16 coordinates used by the host's
/// JSON diagnostic. Unexpected-token wording outside V8 is host-specific.
pub(crate) fn message(data: &str, error: &serde_json::Error) -> String {
    let display = error.to_string();
    let reason = display.split(" at line ").next().unwrap_or(&display);
    let offset = if error.is_eof() {
        data.len()
    } else {
        byte_offset(data, error.line(), error.column())
    };
    let offset = control_character_offset(data, offset, reason);
    let prefix = data.get(..offset).unwrap_or_default();
    let previous = prefix.trim_end().chars().next_back();
    let current = data.get(offset..).unwrap_or_default().chars().next();
    let description = match reason {
        "EOF while parsing an object" => match previous {
            Some('{') => "Expected property name or '}'",
            Some(',') => "Expected double-quoted property name",
            Some('"') if missing_colon(prefix) => "Expected ':' after property name",
            _ => "Expected ',' or '}' after property value",
        },
        "key must be a string" | "trailing comma" if previous == Some('{') => "Expected property name or '}'",
        "key must be a string" => "Expected double-quoted property name",
        "trailing comma" if current == Some('}') => "Expected double-quoted property name",
        "expected `:`" => "Expected ':' after property name",
        "expected `,` or `}`" => "Expected ',' or '}' after property value",
        "expected `,` or `]`" => "Expected ',' or ']' after array element",
        "EOF while parsing a list" if !matches!(previous, Some('[' | ',')) => "Expected ',' or ']' after array element",
        "EOF while parsing a string" => "Unterminated string",
        "invalid escape" if in_unicode_escape(prefix) => "Bad Unicode escape",
        "invalid escape" => "Bad escaped character",
        "invalid unicode code point" => "Bad Unicode escape",
        "control character (\\u0000-\\u001F) found while parsing a string" => "Bad control character in string literal",
        "trailing characters" => "Unexpected non-whitespace character after JSON",
        "invalid number" => match previous {
            Some('.') => "Unterminated fractional number",
            Some('e' | 'E' | '+' | '-') if !matches!(current, Some('0'..='9')) => "Exponent part is missing a number",
            _ => "Unexpected number",
        },
        _ if error.is_eof() && previous == Some(',') && inside_object(prefix) => "Expected double-quoted property name",
        _ if error.is_eof() => return "Unexpected end of JSON input".into(),
        "expected ident" | "expected value" | "trailing comma" => return unexpected(data, offset, current),
        _ => return display,
    };
    let position = prefix.encode_utf16().count();
    let (line, column) = line_column(prefix);
    let context = if reason == "trailing characters" {
        ""
    } else {
        " in JSON"
    };
    format!("{description}{context} at position {position} (line {line} column {column})")
}

fn control_character_offset(data: &str, offset: usize, reason: &str) -> usize {
    // serde_json has already consumed LF when it reports its new line number.
    let previous = offset.saturating_sub(1);
    if reason.starts_with("control character") && data.as_bytes().get(previous) == Some(&b'\n') {
        previous
    } else {
        offset
    }
}

fn in_unicode_escape(prefix: &str) -> bool {
    prefix
        .rsplit_once('\\')
        .and_then(|(_, escape)| escape.strip_prefix('u'))
        .is_some_and(|digits| digits.len() < 4 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn inside_object(prefix: &str) -> bool {
    let mut containers = Vec::new();
    let mut in_string = false;
    let mut bytes = prefix.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' if in_string => {
                bytes.next();
            }
            b'"' => in_string = !in_string,
            b'{' | b'[' if !in_string => containers.push(byte),
            b'}' | b']' if !in_string => {
                containers.pop();
            }
            _ => {}
        }
    }
    containers.last() == Some(&b'{')
}

fn byte_offset(data: &str, line: usize, column: usize) -> usize {
    let start = data
        .split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(str::len)
        .sum::<usize>();
    let offset = start.saturating_add(column.saturating_sub(1)).min(data.len());
    data.floor_char_boundary(offset)
}

fn line_column(prefix: &str) -> (usize, usize) {
    let lines = prefix.bytes().filter(|byte| *byte == b'\n').count()
        + prefix
            .match_indices('\r')
            .filter(|(i, _)| !prefix.get(i + 1..).is_some_and(|tail| tail.starts_with('\n')))
            .count();
    let column = prefix
        .rsplit(['\n', '\r'])
        .next()
        .unwrap_or_default()
        .encode_utf16()
        .count();
    (lines + 1, column + 1)
}

fn missing_colon(prefix: &str) -> bool {
    // EOF immediately after a quoted object key comes through as an object EOF.
    // Parse the same prefix with a colon to distinguish a key from a value.
    let with_colon = format!("{prefix}:");
    serde_json::from_str::<serde_json::Value>(&with_colon).is_err_and(|error| error.is_eof())
}

fn unexpected(data: &str, offset: usize, current: Option<char>) -> String {
    if matches!(data, "undefined" | "NaN" | "Infinity" | "[object Object]") {
        return format!("\"{data}\" is not valid JSON");
    }
    let Some(current) = current else {
        return "Unexpected end of JSON input".into();
    };
    let snippet = if data.encode_utf16().count() < 21 {
        format!("\"{data}\"")
    } else {
        let start = data.floor_char_boundary(offset.saturating_sub(10));
        let end = data.ceil_char_boundary(offset.saturating_add(10).min(data.len()));
        let leading = if start == 0 { "" } else { "..." };
        let trailing = if end == data.len() { "" } else { "..." };
        format!("{leading}\"{}\"{trailing}", data.get(start..end).unwrap_or_default())
    };
    format!("Unexpected token '{current}', {snippet} is not valid JSON")
}
