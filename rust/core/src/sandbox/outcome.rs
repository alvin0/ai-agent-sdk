use serde::Deserialize;
use serde_json::{Value, json};

use super::json::utf16_prefix;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    exit_code: Option<f64>,
    stderr: String,
    signal: Option<String>,
    child_started: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialect {
    denial_signatures: Vec<String>,
    runner_failure_rules: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    allowed_exit_codes: Option<Vec<f64>>,
    fatal_signatures: Vec<String>,
    informational_lines: Option<Vec<String>>,
    excluded_signatures: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct Classification {
    kind: String,
    evidence: Option<String>,
}

fn matches(line: &str, signatures: &[String]) -> bool {
    let line = line.to_lowercase();
    signatures
        .iter()
        .any(|signature| !signature.is_empty() && line.contains(&signature.to_lowercase()))
}

pub fn classify(outcome: &Outcome, dialect: &Dialect) -> Value {
    if outcome.exit_code == Some(0.0) {
        return json!({ "kind": "success" });
    }
    let lines: Vec<_> = outcome
        .stderr
        .split_inclusive('\n')
        .map(|line| {
            line.strip_suffix('\n')
                .map_or(line, |line| line.strip_suffix('\r').unwrap_or(line))
        })
        .collect();
    if outcome.child_started != Some(true) {
        for rule in &dialect.runner_failure_rules {
            if rule
                .allowed_exit_codes
                .as_ref()
                .is_some_and(|codes| !outcome.exit_code.is_some_and(|code| codes.contains(&code)))
            {
                continue;
            }
            let evidence = lines.iter().find(|line| {
                let trimmed = line.trim_matches(js_whitespace);
                !rule
                    .informational_lines
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .any(|info| trimmed.to_lowercase() == info.trim_matches(js_whitespace).to_lowercase())
                    && !matches(trimmed, rule.excluded_signatures.as_deref().unwrap_or_default())
                    && matches(line, &rule.fatal_signatures)
            });
            if let Some(evidence) = evidence {
                return json!({ "kind": "runner-failure", "evidence": evidence });
            }
        }
    }
    if outcome.signal.as_deref() == Some("SIGSYS") || outcome.exit_code == Some(159.0) {
        return json!({ "kind": "denied", "evidence": "process killed by SIGSYS (seccomp)" });
    }
    if !matches!(outcome.exit_code, Some(2.0 | 126.0 | 127.0))
        && let Some(evidence) = lines.iter().find(|line| matches(line, &dialect.denial_signatures))
    {
        return json!({ "kind": "denied", "evidence": evidence });
    }
    json!({ "kind": "command-failure" })
}

pub fn js_whitespace(character: char) -> bool {
    matches!(character, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

pub fn annotate(stderr: &str, classification: &Classification, mode: &str) -> String {
    let evidence = classification.evidence.as_deref().unwrap_or_default();
    let note = match classification.kind.as_str() {
        "success" | "command-failure" => return stderr.into(),
        "runner-failure" => format!(
            "[sandbox] The sandbox runner failed before the command ran; the command did not execute. {evidence}"
        ),
        _ => format!("[sandbox] Blocked by sandbox mode '{mode}'. {evidence}"),
    };
    let separator = if stderr.is_empty() || stderr.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    format!("{stderr}{separator}{}\n", note.trim_matches(js_whitespace))
}

fn evidence_path(evidence: &str) -> Option<&str> {
    for (index, _) in evidence.char_indices() {
        let tail = evidence.get(index..)?;
        let prefix = match tail.as_bytes() {
            [b'/', ..] => 1,
            [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic() => 3,
            _ => continue,
        };
        let body = tail.get(prefix..)?;
        let end = body
            .find(|character| js_whitespace(character) || matches!(character, ':' | '\'' | '"'))
            .unwrap_or(body.len());
        if prefix > 1 || end > 0 {
            return tail.get(..prefix + end);
        }
    }
    None
}

pub fn violation(classification: &Classification, backend: &str, mode: &str) -> Option<Value> {
    let evidence = classification.evidence.as_deref().unwrap_or_default();
    let reason = match classification.kind.as_str() {
        "runner-failure" => "runner-failure",
        "denied" => {
            let lower = evidence.to_lowercase();
            [
                ("operation not permitted", "operation-not-permitted"),
                ("permission denied", "permission-denied"),
                ("read-only file system", "read-only-filesystem"),
                ("erofs", "read-only-filesystem"),
            ]
            .into_iter()
            .find(|(signature, _)| lower.contains(signature))
            .map_or("policy-denied", |(_, reason)| reason)
        }
        _ => return None,
    };
    let mut result = json!({ "backend": backend, "reason": reason, "mode": mode });
    if let Some(path) = evidence_path(evidence)
        && let Some(fields) = result.as_object_mut()
    {
        fields.insert("path".into(), json!(path));
    }
    if let Some(fields) = result.as_object_mut() {
        fields.insert("snippet".into(), json!(utf16_prefix(evidence, 512)));
    }
    Some(result)
}
