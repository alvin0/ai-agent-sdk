use serde_json::Value;

use super::{integer, program::js_space};

const HEADER: &str = "declare const tools: {\n";
const FOOTER: &str = "};";

fn comment(text: &str) -> String {
    let mut text = text.replace("*/", "* /");
    let mut in_space = false;
    text.retain(|character| {
        let keep = !in_space || !js_space(character);
        in_space = js_space(character);
        keep
    });
    text.chars().map(|c| if js_space(c) { ' ' } else { c }).collect()
}

fn key(name: &str) -> String {
    let mut chars = name.chars();
    if chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '_' | '$'))
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$'))
    {
        return name.into();
    }
    let quoted = Value::String(name.into()).to_string();
    format!(
        "'{}'",
        quoted
            .get(1..quoted.len().saturating_sub(1))
            .unwrap_or_default()
            .replace('\'', "\\'")
    )
}

struct Schema<'a> {
    root: &'a Value,
    active: Vec<&'a Value>,
    visits: usize,
    limit: usize,
}

impl<'a> Schema<'a> {
    fn new(root: &'a Value, limit: usize) -> Self {
        Self {
            root,
            limit,
            active: Vec::new(),
            visits: 0,
        }
    }

    fn render(&mut self, value: &'a Value) -> Option<String> {
        self.visits += 1;
        if self.visits > self.limit {
            return None;
        }
        if !value.is_object() || self.active.len() >= 64 || self.active.iter().any(|entry| std::ptr::eq(*entry, value))
        {
            return Some("unknown".into());
        }
        self.active.push(value);
        let result = self.render_schema(value);
        self.active.pop();
        result.filter(|text| text.encode_utf16().count() <= self.limit)
    }

    fn render_schema(&mut self, value: &'a Value) -> Option<String> {
        if let Some(reference) = value.get("$ref").and_then(Value::as_str) {
            let target = if reference.starts_with("#/$defs/") || reference.starts_with("#/definitions/") {
                reference
                    .strip_prefix('#')
                    .and_then(|pointer| self.root.pointer(pointer))
            } else {
                None
            };
            return self.render(target.unwrap_or(&Value::Null));
        }
        if let Some(values) = value.get("enum").and_then(Value::as_array) {
            return Some(if values.is_empty() {
                "never".into()
            } else {
                values.iter().map(Value::to_string).collect::<Vec<_>>().join(" | ")
            });
        }
        let name = field(value, "type");
        if let Some(names) = name.as_array() {
            let types = names
                .iter()
                .map(|name| self.named(name, value))
                .collect::<Option<Vec<_>>>()?;
            Some(types.join(" | "))
        } else {
            self.named(name, value)
        }
    }

    fn named(&mut self, name: &Value, value: &'a Value) -> Option<String> {
        Some(match name.as_str().unwrap_or_default() {
            "integer" | "number" => "number".into(),
            name @ ("string" | "boolean" | "null") => name.into(),
            "array" => format!("Array<{}>", self.render(field(value, "items"))?),
            "object" => self.object(value)?,
            _ => "unknown".into(),
        })
    }

    fn object(&mut self, value: &'a Value) -> Option<String> {
        let required = field(value, "required").as_array();
        let extra = field(value, "additionalProperties");
        let mut fields = Vec::new();
        let mut types = Vec::new();
        let mut optional = false;
        let properties = value.get("properties").and_then(Value::as_object);
        for (name, value) in properties.into_iter().flatten() {
            let kind = self.render(value)?;
            let present = required.is_some_and(|list| list.iter().any(|item| item == name));
            optional |= !present;
            let operator = if present { ": " } else { "?: " };
            fields.push(format!("{}{operator}{kind}", key(name)));
            types.push(kind);
        }
        if fields.is_empty() {
            let kind = if extra == false {
                "never".into()
            } else {
                self.render(extra)?
            };
            return Some(format!("Record<string, {kind}>"));
        }
        if extra.is_object() {
            let mut index = vec![self.render(extra)?];
            let mut seen: std::collections::HashSet<_> = index.iter().cloned().collect();
            index.extend(types.into_iter().filter(|kind| seen.insert(kind.clone())));
            if optional {
                index.push("undefined".into());
            }
            fields.push(format!("[key: string]: {}", index.join(" | ")));
        }
        Some(format!("{{ {} }}", fields.join("; ")))
    }
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn entry(tool: &Value, limit: usize, direct: bool) -> Option<String> {
    let parameters = field(tool, "parameters");
    let schema = field(tool, "outputSchema");
    let input = Schema::new(parameters, limit).render(parameters)?;
    let output = if field(tool, "output") == "declared" && !schema.is_null() {
        Schema::new(schema, limit).render(schema)?
    } else {
        "unknown".into()
    };
    let hint = if output == "unknown" {
        " /* output shape unknown: inspect a sample first */"
    } else {
        ""
    };
    let result = if direct { output } else { format!("Promise<{output}>") };
    let name = key(field(tool, "name").as_str().unwrap_or_default());
    let description = comment(field(tool, "description").as_str().unwrap_or_default());
    Some(format!(
        "  /** {description} */\n  {name}(input: {input}): {result};{hint}\n"
    ))
}

fn omission(names: &[&str], room: usize) -> String {
    if names.is_empty() {
        return String::new();
    }
    let full = format!("  /* Omitted: {} */\n", names.join(", "));
    if full.len() <= room {
        return full;
    }
    let short = format!("  /* Omitted {} tools */\n", names.len());
    if short.len() <= room { short } else { String::new() }
}

pub fn render(tools: &Value, options: &Value) -> Result<String, String> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "A validated nonnegative integer budget saturates to the addressable allocation size"
    )]
    let limit = match options.get("maxBytes").filter(|v| !v.is_null()) {
        Some(value) => integer(value, 0.0).ok_or("maxBytes must be a nonnegative safe integer")? as usize,
        None => 24 * 1024,
    };
    let Some(mut room) = limit.checked_sub(HEADER.len() + FOOTER.len()) else {
        return Ok(String::new());
    };
    let tools = tools.as_array().map_or(&[][..], Vec::as_slice);
    let direct = field(options, "callStyle") == "direct";
    let entries = tools.iter().map(|tool| entry(tool, limit, direct)).collect::<Vec<_>>();
    let total = entries
        .iter()
        .try_fold(0usize, |size, text| size.checked_add(text.as_ref()?.len()));
    if total.is_some_and(|size| size <= room) {
        return Ok(format!(
            "{HEADER}{}{FOOTER}",
            entries.into_iter().flatten().collect::<String>()
        ));
    }
    let names = tools
        .iter()
        .map(|tool| comment(&key(field(tool, "name").as_str().unwrap_or_default())))
        .collect::<Vec<_>>();
    let mut omitted = (0..tools.len()).collect::<Vec<_>>();
    let mut body = String::from(HEADER);
    for (index, text) in entries.into_iter().enumerate() {
        let Some(text) = text.filter(|text| text.len() <= room) else {
            continue;
        };
        let remaining = omitted
            .iter()
            .filter(|i| **i != index)
            .filter_map(|i| names.get(*i).map(String::as_str))
            .collect::<Vec<_>>();
        if text.len() + omission(&remaining, room).len() <= room {
            omitted.retain(|i| *i != index);
            room -= text.len();
            body.push_str(&text);
        }
    }
    let remaining = omitted
        .iter()
        .filter_map(|i| names.get(*i).map(String::as_str))
        .collect::<Vec<_>>();
    body.push_str(&omission(&remaining, room));
    body.push_str(FOOTER);
    Ok(body)
}
