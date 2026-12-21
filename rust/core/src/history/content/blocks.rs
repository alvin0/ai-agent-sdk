use super::{Claim, Node, Validation, integer, invalid, nonempty, object, one_of, require, required_text, typed};
use std::collections::HashSet;

const MAX_DEPTH: usize = 64;

pub(super) fn array(value: &Node<'_>, path: &str, claim: &mut Claim<'_>) -> Validation {
    Validator {
        claim,
        ancestors: HashSet::new(),
    }
    .array(value, path, 0)
}

struct Validator<'a, 'b> {
    claim: &'a mut Claim<'b>,
    ancestors: HashSet<u64>,
}

impl Validator<'_, '_> {
    fn array(&mut self, value: &Node<'_>, path: &str, depth: usize) -> Validation {
        let length = value.len().ok_or_else(|| invalid(format!("{path} must be an array")))?;
        for index in 0..length {
            self.block(&value.item(index)?, &format!("{path}[{index}]"), depth)?;
        }
        Ok(())
    }

    fn block(&mut self, value: &Node<'_>, path: &str, depth: usize) -> Validation {
        require(depth <= MAX_DEPTH, || {
            format!("{path} exceeds the maximum content depth")
        })?;
        object(value, path)?;
        if let Some(id) = value.identity() {
            require(self.ancestors.insert(id), || format!("{path} must not contain a cycle"))?;
        }
        let result = self.fields(value, path, depth);
        if let Some(id) = value.identity() {
            self.ancestors.remove(&id);
        }
        result
    }

    fn fields(&mut self, value: &Node<'_>, path: &str, depth: usize) -> Validation {
        match nonempty(&value.field("type")?, &format!("{path}.type"))? {
            "text" => text(value, path),
            "reasoning" => reasoning(value, path),
            "image" => media_source(&value.field("source")?, &format!("{path}.source"), false),
            "document" => document(value, path),
            "native-tool-call" => {
                self.tool_call(value, path, "native tool")?;
                optional_text(value, "status", path)?;
                self.array(&value.field("content")?, &format!("{path}.content"), depth + 1)
            }
            "tool-call" => {
                self.tool_call(value, path, "tool call")?;
                typed(
                    &value.field("arguments")?,
                    &format!("{path}.arguments"),
                    is_text,
                    "a string",
                )
            }
            "tool-result" => {
                required_text(value, "toolCallId", path)?;
                optional_bool(value, "isError", path)?;
                self.array(&value.field("content")?, &format!("{path}.content"), depth + 1)
            }
            _ => Ok(()),
        }
    }

    fn tool_call(&mut self, value: &Node<'_>, path: &str, kind: &str) -> Validation {
        let id = value.field("id")?;
        (self.claim)(kind, nonempty(&id, &format!("{path}.id"))?)?;
        required_text(value, "name", path)
    }
}

fn is_text(value: &Node<'_>) -> bool {
    value.text().is_some()
}

fn optional_text(value: &Node<'_>, name: &str, path: &str) -> Validation {
    typed(
        &value.field(name)?,
        &format!("{path}.{name}"),
        |v| v.missing() || is_text(v),
        "a string",
    )
}

fn optional_bool(value: &Node<'_>, name: &str, path: &str) -> Validation {
    typed(
        &value.field(name)?,
        &format!("{path}.{name}"),
        |v| v.missing() || v.boolean().is_some(),
        "a boolean",
    )
}

fn text(value: &Node<'_>, path: &str) -> Validation {
    typed(&value.field("text")?, &format!("{path}.text"), is_text, "a string")?;
    let phase = value.field("phase")?;
    require(
        phase.missing() || phase.string_choice(&["commentary", "final-answer"])?,
        || format!("{path}.phase is invalid"),
    )?;
    let annotations = value.field("annotations")?;
    if !annotations.missing() {
        let length = annotations
            .len()
            .ok_or_else(|| invalid(format!("{path}.annotations must be an array")))?;
        for index in 0..length {
            annotation(&annotations.item(index)?, &format!("{path}.annotations[{index}]"))?;
        }
    }
    Ok(())
}

fn annotation(value: &Node<'_>, path: &str) -> Validation {
    object(value, path)?;
    if nonempty(&value.field("type")?, &format!("{path}.type"))? != "url-citation" {
        return Ok(());
    }
    required_text(value, "url", path)?;
    optional_text(value, "title", path)?;
    for name in ["startIndex", "endIndex"] {
        typed(
            &value.field(name)?,
            &format!("{path}.{name}"),
            |v| v.missing() || integer(v, 0.0),
            "a non-negative integer",
        )?;
    }
    Ok(())
}

fn reasoning(value: &Node<'_>, path: &str) -> Validation {
    typed(&value.field("text")?, &format!("{path}.text"), is_text, "a string")?;
    let kind = value.field("kind")?;
    require(
        kind.missing() || matches!(kind.text(), Some("summary" | "content")),
        || format!("{path}.kind must be summary or content"),
    )
}

fn document(value: &Node<'_>, path: &str) -> Validation {
    media_source(&value.field("source")?, &format!("{path}.source"), true)?;
    for name in ["filename", "title", "context"] {
        optional_text(value, name, path)?;
    }
    optional_bool(value, "citations", path)?;
    typed(
        &value.field("pages")?,
        &format!("{path}.pages"),
        |v| v.missing() || integer(v, 1.0),
        "a positive integer",
    )
}

fn media_source(value: &Node<'_>, path: &str, document: bool) -> Validation {
    object(value, path)?;
    match nonempty(&value.field("kind")?, &format!("{path}.kind"))? {
        "base64" => {
            let choices: &[&str] = if document {
                &["application/pdf"]
            } else {
                &["image/jpeg", "image/png", "image/gif", "image/webp"]
            };
            one_of(value, "mediaType", path, choices)?;
            typed(&value.field("data")?, &format!("{path}.data"), is_text, "a string")
        }
        "url" => required_text(value, "url", path),
        "file" => required_text(value, "fileId", path),
        _ => Err(invalid(format!("{path}.kind is invalid"))),
    }
}
