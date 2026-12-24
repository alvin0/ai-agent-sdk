//! Places the restored public JSDoc of [`public_docs`] above the declarations a facade emits.

#[path = "public_docs.rs"]
mod public_docs;

const PREFIXES: [&str; 5] = ["export ", "declare ", "default ", "abstract ", "async "];
const KINDS: [&str; 8] = [
    "class ",
    "interface ",
    "function* ",
    "function ",
    "const ",
    "let ",
    "type ",
    "enum ",
];
const MODIFIERS: [&str; 11] = [
    "readonly ",
    "abstract ",
    "static ",
    "protected ",
    "private ",
    "public ",
    "override ",
    "async ",
    "get ",
    "set ",
    "declare ",
];

pub(super) fn apply(path: &str, text: String) -> String {
    let rows: Vec<_> = public_docs::FACADE_DOCS.iter().filter(|row| row.0 == path).collect();
    if rows.is_empty() {
        return text;
    }
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for (_, top, member, docs) in rows {
        let Some(start) = lines.iter().position(|line| declares(line, top)) else {
            continue;
        };
        let target = if member.is_empty() {
            Some(start)
        } else {
            member_line(&lines, start, member)
        };
        let Some(target) = target else {
            continue;
        };
        let indent: String = lines[target].chars().take_while(|c| c.is_whitespace()).collect();
        let mut first = target;
        if first > 0 && lines[first - 1].trim_end().ends_with("*/") {
            first -= 1;
            while first > 0 && !lines[first].trim_start().starts_with("/**") {
                first -= 1;
            }
        }
        lines.splice(first..target, docs.iter().map(|line| format!("{indent}{line}")));
    }
    let mut output = lines.join("\n");
    if text.ends_with('\n') {
        output.push('\n');
    }
    output
}

fn strip<'a>(mut text: &'a str, prefixes: &[&str]) -> &'a str {
    while let Some(rest) = prefixes.iter().find_map(|prefix| text.strip_prefix(prefix)) {
        text = rest;
    }
    text
}

fn named(text: &str, name: &str, follow: &str) -> bool {
    text.strip_prefix(name)
        .and_then(|rest| rest.chars().next())
        .is_some_and(|next| follow.contains(next))
}

/// A top-level declaration of `name`, exported or not.
fn declares(line: &str, name: &str) -> bool {
    if line.starts_with(char::is_whitespace) {
        return false;
    }
    let rest = strip(line, &PREFIXES);
    KINDS
        .iter()
        .filter_map(|kind| rest.strip_prefix(kind))
        .any(|rest| named(rest, name, " <=({:;"))
}

/// The first line of `member` directly inside the block opened by the declaration at `start`.
fn member_line(lines: &[String], start: usize, member: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (index, line) in lines.iter().enumerate().skip(start) {
        if depth == 1 && named(strip(line.trim_start(), &MODIFIERS), member, "?:(<= ") {
            return Some(index);
        }
        for character in line.chars() {
            match character {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if depth <= 0 && index > start && line.contains('}') {
            return None;
        }
    }
    None
}
