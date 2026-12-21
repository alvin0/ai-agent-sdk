use crate::{
    embedding::{default_token_estimate, defaults, profile, usable_limit, usage},
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::{from_units, text_size, units},
};
use serde_json::{Map, Value, json};

use super::retry::{number_fact, read_number};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "embeddingProfile" => default_profile(host),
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
        "embeddingEstimateText" => Ok(json!(text_size(input.as_str().unwrap_or_default()).1.div_ceil(4))),
        "embeddingEstimateBytes" => Ok(number_fact(default_token_estimate(read_number(input)))),
        _ => Err(Fault::new("TypeError", "Unknown embedding profile operation")),
    }
}

fn number_at(value: &Value, index: usize) -> f64 {
    value.get(index).map_or(f64::NAN, read_number)
}

fn default_profile(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let provider = host("model", json!("provider"))?;
    let id = host("model", json!("id"))?;
    let (provider, id) = (provider.as_str().unwrap_or_default(), id.as_str().unwrap_or_default());
    let model_identity = json!(format!("{provider}:{id}"));
    let identity = capability(host, "compatibilityIdentity")?.unwrap_or_else(|| model_identity.clone());
    let representation = capability(host, "representation")?.unwrap_or_else(|| json!("dense-float32"));
    let declared = capability(host, "defaultDimensions")?;
    let mut output = Map::from_iter([("modelIdentity".into(), model_identity)]);
    let present = host("model", json!("modelRevision"))?;
    if present != Value::Bool(false) {
        output.insert("modelRevision".into(), host("model", json!("modelRevisionValue"))?);
    }
    let requested = host("request", json!("dimensions"))?;
    let dimensions = non_null(requested)
        .or(declared.and_then(non_null))
        .unwrap_or_else(|| json!(0));
    output.extend([
        ("dimensions".into(), dimensions),
        ("representation".into(), representation),
        ("normalization".into(), json!("unknown")),
    ]);
    for key in ["documentRecipeRevision", "queryRecipeRevision"] {
        output.insert(key.into(), revision(host, key)?);
    }
    output.insert("compatibilityIdentity".into(), identity);
    output.insert("profileRevision".into(), revision(host, "profileRevision")?);
    Ok(Value::Object(output))
}

fn revision(host: &mut Effect<'_>, name: &str) -> Result<Value, Fault> {
    Ok(non_null(host("request", json!(name))?).unwrap_or_else(|| json!("1")))
}

fn non_null(value: Value) -> Option<Value> {
    (!value.is_null()).then_some(value)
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
