use serde_json::{Value, json};

use crate::io::bridge::{PolicyResult, policy_fault};
use crate::js_text::is_js_whitespace;

const SUFFIX: &str = "...[truncated]";

pub(super) fn render(input: &Value) -> PolicyResult {
    let id = units(input.get("id"));
    let instructions = units(input.get("instructions"));
    let rows = input.get("resources").and_then(Value::as_array);
    let lines = rows.into_iter().flatten().map(|row| {
        resource(
            units(row.get("path")),
            row.get("sizeChars").and_then(Value::as_str),
            row.get("sizeBytes").and_then(Value::as_str),
        )
    });
    Ok(json!(content(&id, instructions, lines, count(input, "maxChars"))))
}

pub(super) fn content(
    id: &[u16],
    instructions: Vec<u16>,
    rows: impl Iterator<Item = Vec<u16>>,
    max: usize,
) -> Vec<u16> {
    let mut output = wide("<skill_content id=\"");
    output.extend(escape(id));
    extend(&mut output, "\">\n");
    let mut rows = rows.peekable();
    if rows.peek().is_some() {
        let mut lines = vec![wide(
            "Bundled resources (use search_skill_resources or read_skill_resource):",
        )];
        lines.extend(rows);
        output.extend(bounded_lines(&lines, max));
    } else {
        extend(&mut output, "Bundled resources: none.");
    }
    extend(&mut output, "\n<skill_instructions>\n");
    output.extend(instructions);
    extend(&mut output, "\n</skill_instructions>\n</skill_content>");
    output
}

pub(super) fn resource(path: Vec<u16>, chars: Option<&str>, bytes: Option<&str>) -> Vec<u16> {
    let mut line = wide("- ");
    line.extend(escape(&path));
    if let Some(size) = chars {
        extend(&mut line, &format!(": {size} chars"));
    } else if let Some(size) = bytes {
        extend(&mut line, &format!(": {size} bytes"));
    }
    line
}

pub(super) fn escape(value: &[u16]) -> Vec<u16> {
    let mut result = Vec::new();
    let mut space = false;
    for &unit in value {
        if is_js_whitespace(unit) {
            space = !result.is_empty();
            continue;
        }
        if space {
            result.push(u16::from(b' '));
            space = false;
        }
        match unit {
            38 => extend(&mut result, "&amp;"),
            60 => extend(&mut result, "&lt;"),
            62 => extend(&mut result, "&gt;"),
            _ => result.push(unit),
        }
    }
    result
}

fn bounded_lines(lines: &[Vec<u16>], max: usize) -> Vec<u16> {
    let mut lines_iter = lines.iter();
    let Some(first) = lines_iter.next() else {
        return Vec::new();
    };
    let mut kept = first.clone();
    let mut omitted = lines_iter.len();
    if lines_iter.clone().map(|line| 1 + line.len()).sum::<usize>() + kept.len() <= max {
        for line in lines_iter {
            kept.push(u16::from(b'\n'));
            kept.extend(line);
        }
        return kept;
    }
    for line in lines_iter {
        let marker = omission(omitted - 1);
        if kept.len() + 2 + line.len() + marker.len() > max {
            break;
        }
        kept.push(u16::from(b'\n'));
        kept.extend(line);
        omitted -= 1;
    }
    if omitted > 0 {
        kept.push(u16::from(b'\n'));
        extend(&mut kept, &omission(omitted));
    }
    bounded(kept, max)
}

fn omission(count: usize) -> String {
    format!("- omitted: {count} additional resources")
}

pub(super) fn chunk(input: &Value) -> PolicyResult {
    let content = units(input.get("content"));
    let offset = count(input, "offset");
    let max = count(input, "maxChars");
    let length = content.len();
    if offset > length {
        return Err(policy_fault(
            "RangeError",
            format!("offset {offset} exceeds resource length {length}"),
        ));
    }
    if offset == 0 && length <= max {
        return Ok(json!(content));
    }
    let end = chunk_end(offset, length, max);
    let mut output = wide(&chunk_header(offset, end, length));
    output.push(u16::from(b'\n'));
    output.extend(content.get(offset..end).unwrap_or_default());
    Ok(json!(bounded(output, max)))
}

pub(super) fn chunk_text(content: &str, offset: usize, max: usize) -> String {
    use crate::js_json_utf16::{from_units, text_size, units};

    let length = text_size(content).0;
    if offset == 0 && length <= max {
        return content.to_owned();
    }
    let end = chunk_end(offset, length, max);
    let header = chunk_header(offset, end, length);
    let snippet = from_units(units(content).into_iter().skip(offset).take(end - offset));
    super::resources::bounded(&format!("{header}\n{snippet}"), max)
}

fn chunk_end(offset: usize, length: usize, max: usize) -> usize {
    let provisional = length.min(offset.saturating_add(max.saturating_sub(160).max(1)));
    let header = chunk_header(offset, provisional, length);
    length.min(offset.saturating_add(max.saturating_sub(header.len() + 1).max(1)))
}

fn chunk_header(offset: usize, end: usize, total: usize) -> String {
    let next = if end < total {
        format!("next offset {end}")
    } else {
        "end".into()
    };
    format!("[resource chunk {offset}:{end} of {total}; {next}]")
}

fn bounded(mut value: Vec<u16>, max: usize) -> Vec<u16> {
    if value.len() > max {
        if max <= SUFFIX.len() {
            value.truncate(max);
        } else {
            value.truncate(max - SUFFIX.len());
            extend(&mut value, SUFFIX);
        }
    }
    value
}

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

pub(super) fn extend(output: &mut Vec<u16>, value: &str) {
    output.extend(value.encode_utf16());
}

pub(super) fn units(value: Option<&Value>) -> Vec<u16> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|unit| unit.as_u64().and_then(|unit| u16::try_from(unit).ok()))
        .collect()
}

pub(super) fn count(input: &Value, key: &str) -> usize {
    input
        .get(key)
        .and_then(Value::as_u64)
        .map_or(0, |count| usize::try_from(count).unwrap_or(usize::MAX))
}
