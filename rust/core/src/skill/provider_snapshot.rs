use crate::{
    io::bridge::{PolicyEffect, PolicyResult, policy_fault},
    js_json_utf16::text_size,
    provider_http::policy::js_trim,
};
use serde_json::{Map, Value, json};
mod fields;
use super::SkillCandidateRejectionReason;
use crate::skills::admission::{Scan, SnapshotBudget, SnapshotError};
use fields::Field;
pub(super) use fields::validate_summary;

const META_KEYS: &[&str] = &["revision", "candidates"];
const CANDIDATE_KEYS: &[&str] = &[
    "id",
    "name",
    "description",
    "whenToUse",
    "invocation",
    "source",
    "provider",
    "locator",
];
const REFERENCE_KEYS: &[&str] = &["id", "source", "provider", "catalogRevision", "locator", "resourceBase"];

pub fn dispatch(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "providerCatalogSnapshot" => catalog(input, host),
        "providerSkillReference" => reference(host),
        _ => Err(invalid()),
    }
}

fn catalog(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("object", Value::Null)?;
    exact(&host("keys", Value::Null)?, META_KEYS)?;
    let revision = bounded(&field(host, "revision", false)?, 1024, true).ok_or_else(invalid)?;
    let count = host("catalogLength", Value::Null)?.as_u64().ok_or_else(invalid)?;
    let bytes = number(&host("initialBytes", json!(revision))?);
    let max_count = number(get(input, "maxSkills"));
    let max_bytes = number(get(input, "maxBytes"));
    let strict = get(input, "strict") == true;
    let provider = get(input, "provider");
    let mut budget = SnapshotBudget::new(bytes, max_count, max_bytes);
    let scan = Scan::new(count);
    for index in 0..scan.end {
        let row = capture(index, provider, host);
        let candidate = match row {
            Ok(value) => value,
            Err(reason) => {
                reject(host, reason, strict)?;
                continue;
            }
        };
        let id = get(&candidate, "id").as_str().unwrap_or_default();
        if let Err(first) = budget.inspect(id) {
            excess(host, (first, index), strict)?;
            continue;
        }
        let reference = json!({
            "id": id, "source": get(&candidate, "source"), "provider": provider, "catalogRevision": revision,
        });
        let size = number(&host("stage", json!([candidate, reference]))?);
        if !budget.commit(id, index, size) {
            reject(host, SkillCandidateRejectionReason::CatalogByteLimit, strict)?;
            continue;
        }
        host("commit", Value::Null)?;
    }
    if scan.truncated {
        host("candidate", json!(scan.end)).ok();
        reject(host, SkillCandidateRejectionReason::CandidateLimit, strict)?;
    }
    Ok(json!(revision))
}

fn excess(host: &mut PolicyEffect<'_>, (first, index): (Option<u64>, u64), strict: bool) -> Result<(), Value> {
    let (reason, error) = SnapshotBudget::excess(first, strict);
    reject(host, reason, matches!(error, Some(SnapshotError::Invalid)))?;
    if let Some(SnapshotError::Duplicate(slot)) = error {
        host("duplicate", json!([slot, index]))?;
    }
    Ok(())
}

fn reject(host: &mut PolicyEffect<'_>, reason: SkillCandidateRejectionReason, strict: bool) -> Result<(), Value> {
    host("diagnostic", json!(reason))?;
    if strict {
        return Err(invalid());
    }
    Ok(())
}

type Candidate = Result<Value, SkillCandidateRejectionReason>;

fn capture(index: u64, provider_id: &Value, host: &mut PolicyEffect<'_>) -> Candidate {
    const BAD: SkillCandidateRejectionReason = SkillCandidateRejectionReason::CandidateInvalid;
    host("candidate", json!(index)).map_err(|_| BAD)?;
    host("object", Value::Null).map_err(|_| BAD)?;
    let instructions = field(host, "instructions", true).map_err(|_| BAD)?;
    if !instructions.is_null() {
        if !instructions.as_str().is_some_and(|value| text_size(value).0 <= 40_000) {
            return Err(SkillCandidateRejectionReason::InstructionsInvalid);
        }
        return Err(BAD);
    }
    exact(&host("keys", Value::Null).map_err(|_| BAD)?, CANDIDATE_KEYS).map_err(|_| BAD)?;
    let owner = provider_id.as_str().unwrap_or_default();
    let id = field_text(host, Field::Id, owner)?;
    let provider = field_text(host, Field::Provider, owner)?;
    let name = field_text(host, Field::Name, owner)?;
    let description = field_text(host, Field::Description, owner)?;
    let trigger = field_text(host, Field::Hint, owner)?;
    let invocation = invocation(host).map_err(|_| SkillCandidateRejectionReason::InvocationInvalid)?;
    host("locator", Value::Null).map_err(|_| SkillCandidateRejectionReason::LocatorInvalid)?;
    let source = field_text(host, Field::Source, owner)?;
    let mut result = Map::new();
    result.extend([
        ("id".into(), id),
        ("name".into(), name),
        ("description".into(), description),
    ]);
    if !trigger.is_null() {
        result.insert("whenToUse".into(), trigger);
    }
    if !invocation.is_null() {
        result.insert("invocation".into(), invocation);
    }
    result.extend([("source".into(), source), ("provider".into(), provider)]);
    Ok(Value::Object(result))
}

fn reference(host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("object", Value::Null)?;
    exact(&host("keys", Value::Null)?, REFERENCE_KEYS)?;
    let id = checked(host, "id", 256, false)?;
    let provider = checked(host, "provider", 256, false)?;
    if !identity(&id) || !identity(&provider) {
        return Err(invalid());
    }
    let source = checked(host, "source", 256, false)?;
    let revision = checked(host, "catalogRevision", 1024, true)?;
    host("locator", Value::Null)?;
    let mut result = json!({ "id": id, "source": source, "provider": provider, "catalogRevision": revision });
    if let Some(value) = resource_base(host)?
        && let Some(fields) = result.as_object_mut()
    {
        fields.insert("resourceBase".into(), value);
    }
    Ok(result)
}

fn resource_base(host: &mut PolicyEffect<'_>) -> Result<Option<Value>, Value> {
    let keys = host("resourceBase", Value::Null)?;
    if keys.is_null() {
        return Ok(None);
    }
    exact(&keys, &["kind", "value"])?;
    let kind = host("nested", json!("kind"))?;
    if !matches!(kind.as_str(), Some("directory" | "url" | "opaque")) {
        return Err(invalid());
    }
    let value = bounded(&host("nested", json!("value"))?, 65_536, false).ok_or_else(invalid)?;
    Ok(Some(json!({ "kind": kind, "value": value })))
}

fn invocation(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let keys = host("invocation", Value::Null)?;
    if keys.is_null() {
        return Ok(Value::Null);
    }
    exact(&keys, &["modelInvocable", "userInvocable"])?;
    let model = host("nested", json!("modelInvocable"))?;
    let user = host("nested", json!("userInvocable"))?;
    if !model.is_boolean() || !user.is_boolean() {
        return Err(invalid());
    }
    Ok(json!({ "modelInvocable": model, "userInvocable": user }))
}

fn field_text(host: &mut PolicyEffect<'_>, key: Field, provider: &str) -> Candidate {
    let value = field(host, key.name(), key.optional()).map_err(|_| key.rejection())?;
    if !value.is_null() && !value.is_string() {
        return Err(key.rejection());
    }
    key.validate(value.as_str(), provider)?;
    Ok(value)
}

fn checked(host: &mut PolicyEffect<'_>, name: &str, max: usize, exact: bool) -> PolicyResult {
    bounded(&field(host, name, false)?, max, exact)
        .map(|value| json!(value))
        .ok_or_else(invalid)
}

fn field(host: &mut PolicyEffect<'_>, name: &str, optional: bool) -> PolicyResult {
    host("field", json!([name, optional]))
}

fn exact(keys: &Value, allowed: &[&str]) -> Result<(), Value> {
    if keys.as_array().is_some_and(|keys| {
        keys.iter()
            .all(|key| key.as_str().is_some_and(|key| allowed.contains(&key)))
    }) {
        Ok(())
    } else {
        Err(invalid())
    }
}

fn bounded(value: &Value, max: usize, exact: bool) -> Option<String> {
    let text = value.as_str()?;
    valid_label(text, max, exact).then(|| text.to_owned())
}

pub(super) fn valid_revision(text: &str) -> bool {
    valid_label(text, 1024, true)
}

pub(super) fn valid_label(text: &str, max: usize, exact: bool) -> bool {
    let trimmed = js_trim(text);
    let (units, bytes) = text_size(text);
    !trimmed.is_empty() && (!exact || trimmed == text) && units <= max && bytes <= max
}

fn identity(id: &Value) -> bool {
    super::validation::dispatch("identity", &json!({ "id": id })).is_ok()
}

fn invalid() -> Value {
    policy_fault("TypeError", "Invalid skill snapshot metadata")
}

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_default()
}
