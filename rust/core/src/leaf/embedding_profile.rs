use crate::{
    embedding::{
        default_token_estimate, defaults,
        engine::{Limits, Profile},
        profile, usable_limit, usage,
    },
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::{from_units, text_size, units},
};
use serde_json::{Map, Value, json};

use super::retry::{number_fact, read_number};

/// Estimate embedding input at four UTF-8 bytes per token, rounding up.
pub fn estimate_embedding_tokens(text: &str) -> usize {
    from_bytes(text.len())
}

const fn from_bytes(bytes: usize) -> usize {
    bytes.div_ceil(4)
}

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "embeddingUnlisted" => Ok(unlisted(input)),
        "embeddingProfile" if input.is_object() => Ok(resolve_profile(input)),
        "embeddingProfile" => default_profile(host),
        "embeddingSpace" if input.is_array() => space(input),
        "embeddingLimits" if input.is_array() => {
            let bound = |i: usize| input.get(i).and_then(Value::as_f64);
            let declared = Limits {
                items: bound(0),
                tokens: bound(1),
                bytes: bound(2),
            };
            Ok(json!(Limits::default().resolve(declared)))
        }
        "embeddingLimits" => limits(host),
        "embeddingUnknownCapabilities" => Ok(json!(defaults::CAPABILITY_KEYS)),
        "embeddingSpace" => profile::embedding_space_id(&space_packet(0, host)?)
            .map(|id| json!(from_units(id)))
            .ok_or_else(invalid_packet),
        "embeddingSpaces" => {
            let left = space_packet(0, host)?;
            let right = space_packet(1, host)?;
            profile::embedding_spaces_equal(&left, &right)
                .map(|equal| json!(equal))
                .ok_or_else(invalid_packet)
        }
        "embeddingUsage" => Ok(usage::normalize_embedding_usage(
            input.get(0).filter(|v| !v.is_null()).map(read_number),
            input.get(1).filter(|v| !v.is_null()).map(read_number),
        )
        .public_record()),
        "embeddingUsageStatus" => Ok(json!(usage::coverage(number_at(input, 0), number_at(input, 1)))),
        "embeddingEstimateText" => Ok(json!(from_bytes(text_size(input.as_str().unwrap_or_default()).1))),
        "embeddingEstimateBytes" => Ok(number_fact(default_token_estimate(read_number(input)))),
        _ => Err(Fault::new("TypeError", "Unknown embedding profile operation")),
    }
}

fn number_at(value: &Value, index: usize) -> f64 {
    value.get(index).map_or(f64::NAN, read_number)
}

fn space(input: &Value) -> Result<Value, Fault> {
    let field = |index: usize| input.get(index).and_then(Value::as_str).ok_or_else(invalid_packet);
    let post = input.get(5).and_then(Value::as_str).unwrap_or("none");
    let revision = input.get(6).and_then(Value::as_str);
    let fields = [field(0)?, field(1)?, field(2)?, field(3)?, post, field(4)?];
    Ok(json!(profile::canonical_space(fields, revision)))
}

fn resolve_profile(input: &Value) -> Value {
    let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let profile = Profile::new(text("provider"), text("id"));
    let declared = |key: &str| input.get(key).filter(|v| !v.is_null()).cloned();
    let mut result = Map::from_iter([("modelIdentity".into(), json!(profile.model_identity))]);
    if let Some(revision) = input.get("modelRevision") {
        result.insert("modelRevision".into(), revision.clone());
    }
    let width = declared("dimensions")
        .or_else(|| declared("defaultDimensions"))
        .unwrap_or_else(|| json!(0));
    result.insert("dimensions".into(), width);
    for (key, default) in [
        ("representation", profile.representation),
        ("normalization", profile.normalization),
        ("documentRecipeRevision", profile.document_recipe_revision),
        ("queryRecipeRevision", profile.query_recipe_revision),
        ("compatibilityIdentity", profile.compatibility_identity),
        ("profileRevision", profile.profile_revision),
    ] {
        result.insert(key.into(), declared(key).unwrap_or(Value::String(default)));
    }
    Value::Object(result)
}

fn default_profile(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut facts = Map::new();
    for key in ["provider", "id"] {
        facts.insert(key.into(), host("model", json!(key))?);
    }
    for key in ["compatibilityIdentity", "representation", "defaultDimensions"] {
        if let Some(value) = capability(host, key)? {
            facts.insert(key.into(), value);
        }
    }
    if host("model", json!("modelRevision"))? != Value::Bool(false) {
        facts.insert("modelRevision".into(), host("model", json!("modelRevisionValue"))?);
    }
    for key in [
        "dimensions",
        "documentRecipeRevision",
        "queryRecipeRevision",
        "profileRevision",
    ] {
        facts.insert(key.into(), host("request", json!(key))?);
    }
    Ok(resolve_profile(&Value::Object(facts)))
}

fn capability(host: &mut Effect<'_>, name: &str) -> Result<Option<Value>, Fault> {
    if host("supported", json!(name))? == Value::Bool(true) {
        Ok(Some(host("declared", json!(name))?))
    } else {
        Ok(None)
    }
}

fn limits(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut result = Map::new();
    for &(key, field, fallback) in defaults::BATCH_LIMITS {
        let value = host("override", json!(key))?;
        host("capture", json!(field))?;
        let bound = if usable_limit(read_number(&value)) {
            value
        } else {
            capability(host, field)?
                .filter(|value| usable_limit(read_number(value)))
                .unwrap_or_else(|| json!(fallback))
        };
        result.insert(key.into(), bound);
    }
    Ok(Value::Object(result))
}

fn space_packet(side: u8, host: &mut Effect<'_>) -> Result<Vec<u16>, Fault> {
    let mut flags = 0_u16;
    let mut words = vec![0_u16];
    for (position, field) in ["compatibilityIdentity", "dimensions", "representation", "normalization"]
        .into_iter()
        .enumerate()
    {
        append_field(&mut words, &mut flags, position, host("field", json!([side, field]))?)?;
    }
    if host("postProcessing", json!(side))? == Value::Bool(true) {
        flags |= 128;
        append_field(&mut words, &mut flags, 4, host("field", json!([side, "kind"]))?)?;
        append_field(&mut words, &mut flags, 5, host("field", json!([side, "revision"]))?)?;
    } else {
        append_field(&mut words, &mut flags, 4, json!(["none", false]))?;
        append_field(&mut words, &mut flags, 5, json!(["", false]))?;
    }
    append_field(
        &mut words,
        &mut flags,
        6,
        host("field", json!([side, "profileRevision"]))?,
    )?;
    *words.first_mut().ok_or_else(invalid_packet)? = flags;
    Ok(words)
}

fn append_field(words: &mut Vec<u16>, flags: &mut u16, position: usize, field: Value) -> Result<(), Fault> {
    let text = field.get(0).and_then(Value::as_str).ok_or_else(invalid_packet)?;
    let units = units(text);
    let length = u32::try_from(units.len()).map_err(|_| invalid_packet())?.to_be_bytes();
    let [a, b, c, d] = length;
    words.extend([u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])]);
    words.extend(units);
    if field.get(1) == Some(&Value::Bool(true)) {
        *flags |= 1 << position;
    }
    Ok(())
}

fn invalid_packet() -> Fault {
    Fault::new("Error", "Invalid embedding profile wire data")
}

/// Resolve the handle's built-in adapter generation using the SDK catalog defaults.
fn unlisted(input: &Value) -> Value {
    let number = |name: &str| input.get(name).and_then(Value::as_f64);
    let requested = Limits {
        items: number("maxItems"),
        tokens: number("maxTokens"),
        bytes: number("maxBytes"),
    };
    let [items, tokens, bytes] = requested.resolve(Limits::default());
    let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let mut profile = Profile::new(text("provider"), text("id"));
    profile.dimensions = number("dimensions").unwrap_or_default();
    let bounds = json!({"maxItems":items,"maxTokens":tokens,"maxBytes":bytes});
    json!({"profile":resolve_profile(input),"spaceId":profile.space(),"limits":bounds})
}
