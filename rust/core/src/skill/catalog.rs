use serde_json::{Value, json};

use super::render::{count, escape, extend, units, wide};
use crate::io::bridge::{PolicyEffect, PolicyResult};

pub(crate) fn listed<T>(skill: T, model_invocable: bool) -> Option<T> {
    model_invocable.then_some(skill)
}

pub(crate) const SEPARATOR: &str = "\n\n";
const HEADER: &str = concat!(
    "<available_skills>\nSkills contain instructions not loaded yet. When a request matches one, ",
    "call load_skill before acting. Only the ids below are valid.",
);
const FOOTER: &str = "</available_skills>";

pub(super) fn render(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let max_chars = count(input, "maxChars");
    let rows = (0..count(input, "count")).filter_map(|index| {
        let row = match host("entry", json!(index)) {
            Ok(row) if row.is_null() => return None,
            Ok(row) => row,
            Err(error) => return Some(Err(error)),
        };
        Some(Ok(entry(
            units(row.get("id")),
            units(row.get("name")),
            units(row.get("description")),
            row.get("whenToUse").map(|hint| units(Some(hint))),
        )))
    });
    bounded(rows, max_chars).map(|text| json!(text))
}

pub(super) fn bounded(
    entries: impl Iterator<Item = Result<Vec<u16>, Value>>,
    max_chars: usize,
) -> Result<Option<Vec<u16>>, Value> {
    let empty_length = HEADER.len() + FOOTER.len() + 1;
    let mut length = empty_length;
    let mut rows = Vec::new();
    let mut omitted = 0usize;
    for entry in entries {
        let entry = entry?;
        let candidate = length + entry.len();
        if candidate + 1 + omission(omitted + 1).len() > max_chars {
            omitted += 1;
        } else {
            length = candidate;
            rows.push(entry);
        }
    }
    if rows.is_empty() && omitted == 0 {
        return Ok(None);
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
    Ok(Some(output))
}

pub(super) fn entry(id: Vec<u16>, name: Vec<u16>, description: Vec<u16>, hint: Option<Vec<u16>>) -> Vec<u16> {
    let mut output = Vec::new();
    for (value, label) in [
        (Some(id), "\n- id: "),
        (Some(name), "\n  name: "),
        (Some(description), "\n  description: "),
        (hint, "\n  when_to_use: "),
    ] {
        if let Some(value) = value {
            extend(&mut output, label);
            output.extend(escape(&value));
        }
    }
    output
}

fn omission(count: usize) -> String {
    format!("- omitted: {count} additional skills; ask the host to narrow the catalog")
}
