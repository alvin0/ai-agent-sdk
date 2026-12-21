use super::*;

pub(super) fn call(op: &str, input: &Value, _host: &mut Effect<'_>) -> Reply {
    match op {
        "reports.dependencies" => dependencies(input),
        "reports.prefix" | "reports.truncate" | "reports.fits" => {
            let value = text(input, "text");
            let budget = field(input, "maxBytes")
                .as_u64()
                .and_then(|limit| usize::try_from(limit).ok())
                .unwrap_or(usize::MAX);
            Ok(match op {
                "reports.prefix" => json!(prefix(&utf8(value), budget)),
                "reports.fits" => json!(crate::js_json_utf16::text_size(value).1 <= budget),
                _ => json!(truncate(value, budget)),
            })
        }
        "reports.view" => {
            let mut view = json!({"name":field(input, "name"),"agentId":field(input, "agentId"),
                "conversationId":field(input, "conversationId"),
                    "task":field(input, "task"),
                    "status":field(input, "status"),
                "context":field(input, "context")});
            for key in [
                "dependsOn",
                "writes",
                "role",
                "warnings",
                "specialty",
                "result",
                "error",
            ] {
                if let Some(value) = input.get(key)
                    && (key != "warnings" || !array(value).is_empty())
                {
                    set(&mut view, key, value.clone());
                }
            }
            Ok(view)
        }
        _ => Err(error("Unknown worker report operation")),
    }
}

fn dependencies(input: &Value) -> Reply {
    let budget = field(input, "maxBytes")
        .as_u64()
        .and_then(|limit| usize::try_from(limit).ok())
        .unwrap_or(usize::MAX);
    let rows = array(field(input, "workers")).iter().map(|worker| Dependency {
        name: text(worker, "name"),
        text: text(worker, "text"),
        error: worker.get("error").and_then(Value::as_str),
        closed_without_result: !yes(worker, "hasResult") && field(worker, "status") == "closed",
    });
    Ok(dependency_summary(rows, budget).map_or(NIL, Value::String))
}

pub(crate) struct Dependency<'a> {
    pub(crate) name: &'a str,
    pub(crate) text: &'a str,
    pub(crate) error: Option<&'a str>,
    pub(crate) closed_without_result: bool,
}

pub(crate) fn dependency_summary<'a>(rows: impl Iterator<Item = Dependency<'a>>, budget: usize) -> Option<String> {
    use std::fmt::Write;
    let mut rows = rows.peekable();
    rows.peek()?;
    let mut summary = concat!(
        "Dependency result data: worker addresses are routing metadata. ",
        "Preserve source identifiers supplied in payloads; an absent payload supplies no evidence identifiers.",
    )
    .to_owned();
    let mut truncated = false;
    let absent = "Result payload: absent. No result data was returned.";
    for Dependency {
        name,
        text,
        error,
        closed_without_result,
    } in rows
    {
        if let Some(message) = error {
            let _ = write!(summary, "\n- worker address '{name}' FAILED: {message}\n");
            if text.is_empty() {
                summary.push_str(absent);
            } else {
                let payload = truncate(text, budget);
                truncated |= payload != text;
                let _ = write!(summary, "Partial findings (not a completed task): {payload}");
            }
        } else if closed_without_result {
            let _ = write!(
                summary,
                "\n- worker address '{name}': closed before reporting. {absent}"
            );
        } else {
            let payload = truncate(text, budget);
            let full = payload == text;
            truncated |= !full;
            let label = if full { "Full" } else { "Truncated" };
            let _ = write!(
                summary,
                "\n- worker address '{name}' finished. {label} result payload:\n{payload}"
            );
        }
    }
    if truncated {
        summary.push_str(
            "\nRead truncated results with read_dependency_result, the original worker address and nextOffset.",
        );
    }
    Some(summary)
}

fn utf8(value: &str) -> String {
    String::from_utf16_lossy(&crate::js_json_utf16::units(value))
}

pub(in crate::team) fn prefix(value: &str, budget: usize) -> &str {
    let value = value.get(..value.floor_char_boundary(budget)).unwrap_or_default();
    value.strip_prefix('\u{feff}').unwrap_or(value)
}

pub(in crate::team) fn truncate(value: &str, budget: usize) -> String {
    let decoded = utf8(value);
    if decoded.len() <= budget {
        return value.to_owned();
    }
    let marker = "\n… (truncated; read full result) …\n";
    if budget <= marker.len() {
        return prefix("(truncated)", budget).into();
    }
    let remaining = budget - marker.len();
    let head = prefix(&decoded, remaining.div_ceil(2));
    let tail = decoded
        .get(decoded.ceil_char_boundary(decoded.len() - remaining / 2)..)
        .unwrap_or_default();
    let tail = tail.strip_prefix('\u{feff}').unwrap_or(tail);
    format!("{head}{marker}{tail}")
}

/// Map a checked JS cursor to the encoded string and page to the same byte cap as legacy reports.
pub(crate) fn dependency_page_text(text: &str, offset: u64, budget: usize) -> Option<(String, Option<u64>)> {
    let offset = usize::try_from(offset).ok()?;
    if text.contains(crate::js_json_utf16::MARKER) {
        let units = crate::js_json_utf16::units(text);
        if offset != 0 && units.get(offset).is_some_and(|unit| (0xDC00..=0xDFFF).contains(unit)) {
            return None;
        }
        let remainder = String::from_utf16_lossy(units.get(offset..)?);
        return Some(page(&remainder, offset, budget));
    }
    let mut units = 0;
    for (byte, scalar) in text.char_indices() {
        if units == offset {
            return Some(page(text.get(byte..)?, offset, budget));
        }
        units += scalar.len_utf16();
        if units > offset {
            return None;
        }
    }
    (offset == units).then(|| (String::new(), None))
}

fn page(remainder: &str, offset: usize, budget: usize) -> (String, Option<u64>) {
    let text = prefix(remainder, budget);
    let next = offset + text.encode_utf16().count();
    (
        crate::js_json_utf16::from_units(text.encode_utf16()),
        (text.len() < remainder.len()).then(|| u64::try_from(next).unwrap_or(u64::MAX)),
    )
}
