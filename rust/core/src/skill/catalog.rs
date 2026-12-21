use serde_json::{Value, json};

use super::render::{count, escape, extend, units, wide};
use crate::io::bridge::{PolicyEffect, PolicyResult};

const HEADER: &str = "<available_skills>\nSkills contain instructions not loaded yet. When a request matches one, \
    call load_skill before acting. Only the ids below are valid.";
const FOOTER: &str = "</available_skills>";

pub(super) fn render(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let max_chars = count(input, "maxChars");
    let empty_length = HEADER.len() + FOOTER.len() + 1;
    let mut length = empty_length;
    let mut rows = Vec::new();
    let mut omitted = 0usize;
    for index in 0..count(input, "count") {
        let row = host("entry", json!(index))?;
        if row.is_null() {
            continue;
        }
        let entry = render_entry(&row);
        let candidate = length + entry.len();
        if candidate + 1 + omission(omitted + 1).len() > max_chars {
            omitted += 1;
        } else {
            length = candidate;
            rows.push(entry);
        }
    }
    if rows.is_empty() && omitted == 0 {
        return Ok(Value::Null);
    }
    while omitted > 0 && length + 1 + omission(omitted).len() > max_chars {
        let Some(last) = rows.pop() else { break };
        length -= last.len();
        omitted += 1;
    }
    let mut output = wide(HEADER);
    output.extend(rows.into_iter().flatten());
    if omitted > 0 {
        extend(&mut output, "\n");
        extend(&mut output, &omission(omitted));
    }
    extend(&mut output, "\n");
    extend(&mut output, FOOTER);
    Ok(json!(output))
}

fn render_entry(row: &Value) -> Vec<u16> {
    let mut output = Vec::new();
    for (name, label) in [
        ("id", "\n- id: "),
        ("name", "\n  name: "),
        ("description", "\n  description: "),
        ("whenToUse", "\n  when_to_use: "),
    ] {
        if let Some(value) = row.get(name) {
            extend(&mut output, label);
            output.extend(escape(&units(Some(value))));
        }
    }
    output
}

fn omission(count: usize) -> String {
    format!("- omitted: {count} additional skills; ask the host to narrow the catalog")
}
