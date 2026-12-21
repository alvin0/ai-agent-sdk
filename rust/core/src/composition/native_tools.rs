use serde_json::{Value, json};

use crate::io::bridge::PolicyResult;

const SEARCH: &[(&str, Rule)] = &[
    ("searchContextSize", Rule::Choice(&["low", "medium", "high"])),
    ("allowedDomains", Rule::Domains),
    ("blockedDomains", Rule::Domains),
    ("userLocation", Rule::Location),
    ("maxUses", Rule::Count),
    ("searchContentTypes", Rule::ContentTypes),
];
const IMAGE: &[(&str, Rule)] = &[
    ("size", Rule::Choice(&["auto", "1024x1024", "1536x1024", "1024x1536"])),
    ("quality", Rule::Choice(&["auto", "low", "medium", "high"])),
    ("format", Rule::Choice(&["png", "jpeg", "webp"])),
    ("background", Rule::Choice(&["auto", "transparent", "opaque"])),
    ("partialImages", Rule::Count),
];

enum Rule {
    Choice(&'static [&'static str]),
    Domains,
    Location,
    Count,
    ContentTypes,
}

enum Fault {
    Invalid,
    Type(&'static str),
}

impl Fault {
    fn payload(self) -> Value {
        match self {
            Self::Invalid => json!({"message": "Provider-native tool configuration is invalid",
                "code": "NATIVE_TOOL_CONFIG_INVALID"}),
            Self::Type(message) => json!({"name": "TypeError", "message": message}),
        }
    }
}

pub(super) fn tool(input: &Value) -> PolicyResult {
    validate_tool(input).map_err(Fault::payload)
}

fn validate_tool(input: &Value) -> Result<Value, Fault> {
    let source = object(input)?;
    let kind = required(source, "type")?;
    if kind.as_str() != Some("native") {
        return Err(Fault::Invalid);
    }
    let name = required(source, "name")?;
    let rules = match name.as_str() {
        Some("web-search") => SEARCH,
        Some("image-generation") => IMAGE,
        _ => return Err(Fault::Invalid),
    };
    if source
        .keys()
        .any(|name| !matches!(name.as_str(), "type" | "name") && !rules.iter().any(|(field, _)| *field == name))
    {
        return Err(Fault::Invalid);
    }
    let mut result = json!({"type": kind, "name": name});
    if let Some(result) = result.as_object_mut() {
        for (field, rule) in rules {
            if let Some(value) = source.get(*field) {
                rule.validate(value)?;
                result.insert((*field).to_owned(), rule.capture(value));
            }
        }
    }
    Ok(result)
}

impl Rule {
    fn capture(&self, value: &Value) -> Value {
        if !matches!(self, Self::Location) {
            return value.clone();
        }
        Value::Object(
            ["city", "region", "country", "timezone"]
                .into_iter()
                .filter_map(|key| Some((key.to_owned(), value.get(key)?.clone())))
                .collect(),
        )
    }

    fn validate(&self, value: &Value) -> Result<(), Fault> {
        match self {
            Self::Choice(choices) if value.as_str().is_some_and(|value| choices.contains(&value)) => Ok(()),
            Self::Choice(_) => Err(Fault::Invalid),
            Self::Count
                if value
                    .as_f64()
                    .is_some_and(|n| (0.0..=9_007_199_254_740_991.0).contains(&n) && n.fract() == 0.0) =>
            {
                Ok(())
            }
            Self::Count => Err(Fault::Invalid),
            Self::Domains => {
                for domain in array(value, 128)? {
                    text(domain)?;
                }
                Ok(())
            }
            Self::Location => {
                let location = object(value)?;
                if location
                    .keys()
                    .any(|key| !matches!(key.as_str(), "city" | "region" | "country" | "timezone"))
                {
                    return Err(Fault::Invalid);
                }
                for value in ["city", "region", "country", "timezone"]
                    .iter()
                    .filter_map(|key| location.get(*key))
                {
                    text(value)?;
                }
                Ok(())
            }
            Self::ContentTypes => match array(value, 2)? {
                [one] if content_type(one) => Ok(()),
                [one, two] if content_type(one) && content_type(two) && one != two => Ok(()),
                _ => Err(Fault::Invalid),
            },
        }
    }
}

fn required<'a>(object: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value, Fault> {
    object
        .get(key)
        .ok_or(Fault::Type("Required composition data field is absent"))
}

fn object(input: &Value) -> Result<&serde_json::Map<String, Value>, Fault> {
    input
        .as_object()
        .ok_or(Fault::Type("Expected a composition data object"))
}

fn array(input: &Value, max: usize) -> Result<&[Value], Fault> {
    let items = input
        .as_array()
        .ok_or(Fault::Type("Expected a composition data array"))?;
    if items.len() > max {
        return Err(Fault::Type("Composition array exceeds its bound"));
    }
    Ok(items)
}

fn text(input: &Value) -> Result<&str, Fault> {
    super::bounded_text(input, 1024).ok_or(Fault::Type("Invalid bounded composition text"))
}

fn content_type(value: &Value) -> bool {
    matches!(value.as_str(), Some("text" | "image"))
}

pub(super) fn choice(input: &Value) -> PolicyResult {
    validate_choice(input).map_err(Fault::payload)
}

fn validate_choice(input: &Value) -> Result<Value, Fault> {
    if matches!(input.as_str(), Some("auto" | "none" | "required")) {
        return Ok(input.clone());
    }
    let source = object(input)?;
    if source.keys().any(|key| !matches!(key.as_str(), "type" | "name")) {
        return Err(Fault::Invalid);
    }
    let kind = required(source, "type")?;
    let name = text(required(source, "name")?)?;
    if kind.as_str() == Some("tool")
        || (kind.as_str() == Some("native") && matches!(name, "web-search" | "image-generation"))
    {
        Ok(json!({"type": kind, "name": name}))
    } else {
        Err(Fault::Invalid)
    }
}
