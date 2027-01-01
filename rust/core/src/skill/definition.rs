use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

use super::validation;

/// Defaults applied when an in-memory skill omits invocation flags.
pub const DEFAULT_INVOCATION: [(&str, bool); 2] = [("modelInvocable", true), ("userInvocable", true)];
/// Origin labels for in-memory skills.
pub const DEFAULT_ORIGINS: [(&str, &str); 2] = [("source", "runtime"), ("provider", "inline")];

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "definition" => definition(host),
        "providerDefinition" => provider(host),
        "candidateDefinition" => candidate(input.as_str().unwrap_or_default(), host),
        "definitionResource" => resource(input, host),
        "definitionResourceSummary" => resource_summary(input, host),
        _ => Err(policy_fault("TypeError", "Unknown skill definition operation")),
    }
}

fn definition(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let id = host("identity", Value::Null)?;
    validation::dispatch("identity", &json!({"id":id,"label":"skill"}))?;
    for (field, max, required) in [
        ("name", Some(256), false),
        ("description", Some(2048), true),
        ("whenToUse", Some(2048), false),
        ("instructions", Some(40_000), true),
    ] {
        let value = host("text", json!(field))?;
        if required || value.get("present") == Some(&Value::Bool(true)) {
            text(&value, &label(host, field)?, max, field == "instructions")?;
        }
    }
    let invocation = host("optionalInvocation", Value::Null)?;
    for field in invocation.as_array().into_iter().flatten() {
        if field.get(1) == Some(&Value::Bool(true)) {
            continue;
        }
        validation::dispatch(
            "invocationField",
            &json!({"label":label(host, string(field.get(0).unwrap_or(&Value::Null)))?,"valid":false}),
        )?;
    }
    for field in ["source", "provider", "path", "resourceBase.value"] {
        let value = host("text", json!(field))?;
        if value.get("present") == Some(&Value::Bool(true)) {
            text(&value, &label(host, field)?, None, false)?;
        }
    }
    Ok(Value::Null)
}

fn provider(host: &mut PolicyEffect<'_>) -> PolicyResult {
    if host("kind", Value::Null)? != "skill-provider" {
        return Err(policy_fault("TypeError", "skill provider kind must be skill-provider"));
    }
    text(&host("text", json!("id"))?, "skill provider id", None, false)?;
    for method in ["list", "load", "readResource"] {
        let fact = host("method", json!(method))?;
        if fact == "function" || (method == "readResource" && fact == "undefined") {
            continue;
        }
        let id = host("identity", Value::Null)?;
        let id = string(&id);
        let message = if method == "readResource" {
            format!("skill provider '{id}' readResource must be a function")
        } else {
            format!("skill provider '{id}' must implement {method}()")
        };
        return Err(policy_fault("TypeError", message));
    }
    Ok(Value::Null)
}

fn candidate(provider_id: &str, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if host("object", Value::Null)? != true {
        return reject(host, "candidate-invalid", "skill candidate must be an object");
    }
    let id = host("candidateIdentity", Value::Null)?;
    if let Err(error) = validation::dispatch(
        "identity",
        &json!({"id":id,"label":format!("skill from provider '{provider_id}'")}),
    ) {
        return reject_fault(host, "id-invalid", &error);
    }
    candidate_text(host)?;
    let provider = host("candidateProvider", Value::Null)?;
    if provider != provider_id {
        let id = host("identity", Value::Null)?;
        return reject(
            host,
            "provider-mismatch",
            &format!(
                "skill '{}' declares provider '{}', expected '{provider_id}'",
                string(&id),
                string(&provider),
            ),
        );
    }
    if host("candidateInvocation", Value::Null)? != true {
        let id = host("identity", Value::Null)?;
        return reject(
            host,
            "invocation-invalid",
            &format!("skill '{}' must declare boolean invocation policy", string(&id)),
        );
    }
    Ok(Value::Null)
}

pub(super) fn candidate_fields() -> [(&'static str, u32, &'static str); 5] {
    [
        ("name", 256, "name-invalid"),
        ("description", 2048, "description-invalid"),
        ("whenToUse", 2048, "trigger-invalid"),
        ("source", 256, "candidate-invalid"),
        ("provider", 256, "candidate-invalid"),
    ]
}

fn candidate_text(host: &mut PolicyEffect<'_>) -> Result<(), Value> {
    for (field, max, reason) in candidate_fields() {
        if field == "whenToUse" && host("present", json!(field))? != true {
            continue;
        }
        let captures = host("candidateText", json!([field, reason]))?;
        let value = captures.get(0).unwrap_or(&Value::Null);
        let id = string(captures.get(1).unwrap_or(&Value::Null));
        if let Err(error) = text(value, &format!("skill '{id}' {field}"), Some(max), false) {
            reject_fault(host, reason, &error)?;
        }
    }
    Ok(())
}

pub(super) fn resource(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let path = string(input.get("path").unwrap_or(&Value::Null));
    let id = string(input.get("id").unwrap_or(&Value::Null));
    let label = format!("skill '{id}'");
    validation::dispatch(
        "path",
        &json!({
            "path":path, "length":path.encode_utf16().count(),"label":label,
        }),
    )?;
    let value = host("resourceWidth", Value::Null)?;
    let Some(width) = value.as_u64() else {
        return Err(policy_fault(
            "TypeError",
            format!("{label} resource '{path}' must be text"),
        ));
    };
    if width > super::definition_constants::MAX_SKILL_RESOURCE_CHARS {
        return Err(policy_fault(
            "RangeError",
            format!("{label} resource '{path}' exceeds 40000 characters"),
        ));
    }
    Ok(Value::Null)
}

fn resource_summary(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let id = string(input);
    let path = host("summaryPath", Value::Null)?;
    validation::dispatch(
        "path",
        &json!({
            "path":path.get("path"), "length":path.get("length"),"label":format!("skill '{id}'"),
        }),
    )?;
    for field in ["sizeBytes", "sizeChars"] {
        let fact = host("summarySize", json!(field))?;
        if fact.get("present") == Some(&Value::Bool(true)) {
            let path = string(fact.get("path").unwrap_or(&Value::Null));
            validation::dispatch(
                "size",
                &json!({
                    "value":fact.get("value"),
                    "label":format!("skill '{id}' resource '{path}' {field}"),
                }),
            )?;
        }
    }
    Ok(Value::Null)
}

fn label(host: &mut PolicyEffect<'_>, field: &str) -> Result<String, Value> {
    Ok(format!("skill '{}' {field}", string(&host("identity", Value::Null)?)))
}

pub(super) fn text(fact: &Value, label: &str, max: Option<u32>, instructions: bool) -> PolicyResult {
    validation::dispatch(
        "text",
        &json!({
            "label":label,"nonEmpty":fact.get("nonEmpty"),"length":fact.get("length"),"max":max,
            "suffix":if instructions { "exceed" } else { "exceeds" },
        }),
    )
}

fn reject(host: &mut PolicyEffect<'_>, reason: &str, message: &str) -> PolicyResult {
    host("reject", json!([reason, message]))
}

fn reject_fault(host: &mut PolicyEffect<'_>, reason: &str, error: &Value) -> PolicyResult {
    reject(host, reason, string(error.get("message").unwrap_or(&Value::Null)))
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
