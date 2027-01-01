use super::{AgentSkillOptions, tools::Kind};
use crate::{
    io::{AbortSignal, Host, bridge::callback_error},
    js_json_utf16::{text_size, truncate},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceRequest {
    operation: String,
    options: Limits,
    #[serde(flatten)]
    args: Arguments,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Arguments {
    pub(super) skill_id: String,
    path: Option<String>,
    query: Option<String>,
    section: Option<String>,
    offset: Option<u64>,
    max_chars: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    max_whole_resource_chars: usize,
    max_search_resources: usize,
    max_search_input_chars: usize,
    max_search_result_chars: usize,
    search_limit: usize,
}

pub(super) trait Reader {
    async fn state(&self) -> Result<(Option<bool>, bool), Value>;
    async fn paths(&self) -> Result<Option<Vec<String>>, Value>;
    async fn read(&self, path: &str) -> Result<Option<String>, Value>;
}

struct Callbacks<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<H: Host> Reader for Callbacks<'_, H> {
    async fn state(&self) -> Result<(Option<bool>, bool), Value> {
        let check = self
            .host
            .call("skill.resourceState", Value::Null, self.signal)
            .await
            .map_err(callback_error)?;
        Ok((
            check.get("invocable").and_then(Value::as_bool),
            check.get("activated").and_then(Value::as_bool) == Some(true),
        ))
    }
    async fn paths(&self) -> Result<Option<Vec<String>>, Value> {
        let paths = self
            .host
            .call("skill.resourcePaths", Value::Null, self.signal)
            .await
            .map_err(callback_error)?;
        Ok(paths
            .as_array()
            .map(|values| values.iter().filter_map(Value::as_str).map(String::from).collect()))
    }
    async fn read(&self, path: &str) -> Result<Option<String>, Value> {
        let content = self
            .host
            .call("skill.readResource", json!(path), self.signal)
            .await
            .map_err(callback_error)?;
        Ok(match content {
            Value::String(value) => Some(value),
            _ => None,
        })
    }
}

impl ResourceRequest {
    pub(super) fn new(kind: Kind, args: Arguments, policy: &AgentSkillOptions) -> Self {
        let size = |n| usize::try_from(n).unwrap_or(usize::MAX);
        let options = Limits {
            max_whole_resource_chars: size(policy.max_whole_resource_chars),
            max_search_resources: size(policy.max_search_resources),
            max_search_input_chars: size(policy.max_search_input_chars),
            max_search_result_chars: size(policy.max_search_result_chars),
            search_limit: size(policy.search_limit),
        };
        Self {
            operation: kind.operation().into(),
            options,
            args,
        }
    }
}

pub async fn run(host: &impl Host, input: ResourceRequest, signal: &AbortSignal) -> Result<Value, Value> {
    execute(&Callbacks { host, signal }, input).await
}

pub(super) async fn execute(source: &impl Reader, input: ResourceRequest) -> Result<Value, Value> {
    let (visible, active) = source.state().await?;
    let kind = match input.operation.as_str() {
        "read" => Kind::Read,
        "search" => Kind::Search,
        _ => return Err(fault("TypeError", "Unknown skill resource operation")),
    };
    kind.invocation(visible, active)
        .map_err(|error| fault("Error", error.message(&input.args.skill_id)))?;
    if kind == Kind::Read {
        read(source, &input).await
    } else {
        search(source, &input).await
    }
}

async fn read(source: &impl Reader, input: &ResourceRequest) -> Result<Value, Value> {
    let path = input.args.path.as_deref().unwrap_or_default();
    let Some(content) = source.read(path).await? else {
        return Err(fault(
            "Error",
            format!("skill '{}' has no resource '{path}'", input.args.skill_id),
        ));
    };
    let selected = if let Some(section) = &input.args.section {
        extract_section(&content, path, section)?
    } else {
        content
    };
    let max = input.options.max_whole_resource_chars;
    let max = input.args.max_chars.unwrap_or(max).min(max);
    let offset = input.args.offset.unwrap_or_default();
    let length = width(&selected);
    let index = usize::try_from(offset).unwrap_or(usize::MAX);
    if index > length {
        return Err(fault(
            "RangeError",
            format!("offset {offset} exceeds resource length {length}"),
        ));
    }
    Ok(json!(super::render::chunk_text(&selected, index, max)))
}

fn extract_section(content: &str, path: &str, section: &str) -> Result<String, Value> {
    let lines: Vec<_> = lines(content).collect();
    if let Some((start, level)) = lines.iter().enumerate().find_map(|(index, line)| {
        let (level, title) = heading(line)?;
        (title == section).then_some((index, level))
    }) {
        let end = lines
            .iter()
            .enumerate()
            .skip(start + 1)
            .find(|(_, line)| heading_prefix(line).is_some_and(|(next, _)| next <= level))
            .map_or(lines.len(), |(index, _)| index);
        return Ok(trim(&lines.get(start..end).unwrap_or_default().join("\n")).to_owned());
    }
    let headings = lines
        .iter()
        .filter_map(|line| heading(line).map(|(_, title)| title))
        .collect::<Vec<_>>();
    let names = if headings.is_empty() {
        "none".to_owned()
    } else {
        bounded(&headings.join(", "), 1000)
    };
    Err(fault(
        "Error",
        format!("resource '{path}' has no section '{section}'; sections: {names}"),
    ))
}

async fn search(source: &impl Reader, input: &ResourceRequest) -> Result<Value, Value> {
    let Some(paths) = source.paths().await? else {
        return Err(fault(
            "Error",
            format!(
                "skill '{}' must be loaded before its resources are searched",
                input.args.skill_id
            ),
        ));
    };
    let query = input.args.query.as_deref().unwrap_or_default();
    let mut state = Search {
        input,
        query: query.to_lowercase(),
        hits: String::new(),
        count: 0,
        chars: 0,
    };
    let mut reads = 0;
    let mut truncated = false;
    for path in &paths {
        if reads >= input.options.max_search_resources || state.chars >= input.options.max_search_input_chars {
            truncated = true;
            break;
        }
        reads += 1;
        let Some(content) = source.read(path).await? else {
            continue;
        };
        let remaining = input.options.max_search_input_chars - state.chars;
        let count = width(&content);
        let searchable = truncate(&content, remaining);
        state.chars += count.min(remaining);
        if !state.scan(path, &searchable) {
            return Ok(json!(state.hits));
        }
        if count > remaining {
            truncated = true;
            break;
        }
    }
    Ok(json!(state.finish(query, reads, truncated)))
}

struct Search<'a> {
    input: &'a ResourceRequest,
    query: String,
    hits: String,
    count: usize,
    chars: usize,
}

impl Search<'_> {
    fn finish(mut self, query: &str, reads: usize, truncated: bool) -> String {
        let stop = format!(
            "Search stopped at the configured budget ({reads} resources, {} characters). \
             Narrow the query or read a named resource.",
            self.chars
        );
        if self.count == 0 {
            let mut output = format!("No skill resource matched '{query}'.");
            if truncated {
                output.push('\n');
                output.push_str(&stop);
            }
            return bounded(&output, self.input.options.max_search_result_chars);
        }
        if truncated {
            self.append(&stop);
        }
        self.hits
    }

    fn scan(&mut self, path: &str, content: &str) -> bool {
        let mut title = "(root)";
        for (index, line) in lines(content).enumerate() {
            if let Some((_, heading)) = heading(line) {
                title = heading;
            }
            if !line.to_lowercase().contains(&self.query) {
                continue;
            }
            let id = &self.input.args.skill_id;
            let hit = format!("{id}/{path}:{} [{title}] {}", index + 1, trim(line));
            if !self.append(&hit) || self.count >= self.input.options.search_limit {
                return false;
            }
        }
        true
    }

    fn append(&mut self, line: &str) -> bool {
        let separator = usize::from(self.count > 0);
        let remaining = self
            .input
            .options
            .max_search_result_chars
            .saturating_sub(width(&self.hits) + separator);
        if remaining == 0 {
            return false;
        }
        if separator != 0 {
            self.hits.push('\n');
        }
        self.count += 1;
        self.hits.push_str(&bounded(line, remaining));
        width(line) <= remaining
    }
}

fn lines(content: &str) -> impl Iterator<Item = &str> {
    content
        .split_inclusive('\n')
        .map(|line| {
            line.strip_suffix('\n')
                .map_or(line, |line| line.strip_suffix('\r').unwrap_or(line))
        })
        .chain((content.is_empty() || content.ends_with('\n')).then_some(""))
}

fn heading_prefix(line: &str) -> Option<(usize, &str)> {
    let rest = line.trim_start_matches('#');
    let level = line.len() - rest.len();
    ((1..=6).contains(&level) && rest.starts_with(whitespace)).then_some((level, rest))
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let (level, rest) = heading_prefix(line)?;
    let title = trim(rest);
    if title.contains(['\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    if title.is_empty() {
        // The original heading grammar requires one whitespace unit and a nonempty capture.
        let mut chars = rest.char_indices().rev();
        let (index, last) = chars.next()?;
        return (index > 0 && !matches!(last, '\r' | '\u{2028}' | '\u{2029}')).then_some((level, rest.get(index..)?));
    }
    Some((level, title))
}

fn whitespace(character: char) -> bool {
    u16::try_from(u32::from(character)).is_ok_and(crate::js_text::is_js_whitespace)
}

fn trim(text: &str) -> &str {
    text.trim_matches(whitespace)
}

fn width(text: &str) -> usize {
    text_size(text).0
}

pub(super) fn bounded(text: &str, max: usize) -> String {
    const SUFFIX: &str = "...[truncated]";
    if width(text) <= max {
        return text.to_owned();
    }
    if max <= SUFFIX.len() {
        return truncate(text, max);
    }
    truncate(text, max - SUFFIX.len()) + SUFFIX
}

fn fault(name: &str, message: impl Into<String>) -> Value {
    json!({ "name": name, "message": message.into() })
}
