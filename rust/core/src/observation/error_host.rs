use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn record(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let root = input.get("source").cloned().unwrap_or_default();
    let error = host("isError", root.clone())? == Value::Bool(true);
    let facts = if error {
        error_facts(root, input.get("stack") == Some(&Value::Bool(true)), host)?
    } else {
        plain_facts(root, host)?
    };
    Ok(super::error::record(&facts))
}

fn error_facts(root: Value, stack: bool, host: &mut Host<'_>) -> Result<Value, Fault> {
    let causes = cause_types(&root, host)?;
    let name = property(host, &root, "read", "name")?;
    let message = property(host, &root, "render", "message")?;
    let code = diagnostic(host, &root)?;
    let retryable = property(host, &root, "read", "retryable")?;
    let status = property(host, &root, "read", "status")?;
    let stack = if stack {
        property(host, &root, "read", "stack")?
    } else {
        Value::Null
    };
    Ok(json!({ "kind": "error", "name": name, "message": message,
        "code": code, "retryable": retryable, "status": status, "causeTypes": causes, "stack": stack }))
}

fn plain_facts(root: Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let kind = host("type", root.clone())?;
    if kind == "object" {
        let message = property(host, &root, "own", "message")?;
        if message.is_string() {
            let mut name = property(host, &root, "own", "type")?;
            if name.is_null() {
                name = property(host, &root, "own", "name")?;
            }
            let code = diagnostic(host, &root)?;
            let retryable = property(host, &root, "own", "retryable")?;
            let status = property(host, &root, "own", "status")?;
            return Ok(json!({
                "kind": "record", "name": name, "message": message, "code": code,
                "retryable": retryable, "status": status,
            }));
        }
    }
    let message = host("string", root)?;
    Ok(json!({ "kind": kind, "message": message }))
}

fn diagnostic(host: &mut Host<'_>, root: &Value) -> Result<Value, Fault> {
    let code = host("code", root.clone())?;
    if code.is_null() || code == "AGENT_RUN_FAILED" {
        let diagnostic = host("diagnosticCode", root.clone())?;
        if !diagnostic.is_null() {
            return Ok(diagnostic);
        }
    }
    Ok(code)
}

fn cause_types(root: &Value, host: &mut Host<'_>) -> Result<Vec<Value>, Fault> {
    let mut reasons = Vec::new();
    let mut seen = HashSet::new();
    let mut cause = host("cause", root.clone())?;
    while let Some(id) = cause.as_u64() {
        if reasons.len() == 16 || !seen.insert(id) {
            break;
        }
        if host("isError", cause.clone())? != Value::Bool(true) {
            reasons.push(host("type", cause)?);
            break;
        }
        let name = property(host, &cause, "read", "name")?;
        reasons.push(if name.as_str().is_some_and(|text| !text.is_empty()) {
            name
        } else {
            json!("Error")
        });
        cause = host("cause", cause)?;
    }
    Ok(reasons)
}

fn property(host: &mut Host<'_>, source: &Value, operation: &str, key: &str) -> Result<Value, Fault> {
    host(operation, json!([source, key]))
}
