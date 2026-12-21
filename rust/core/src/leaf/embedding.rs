use crate::{
    embedding::{
        errors::{self, FactKind},
        request::{self, CapabilityDecision},
        result, validation,
    },
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "embeddingPreDispatch" => pre_dispatch(host),
        "embeddingBatchResult" => batch_result(host),
        errors::VALIDATION_OPERATION => error_options(input, host),
        _ => Err(Fault::new("TypeError", "Unknown Core embedding operation")),
    }
}

fn effect(host: &mut Effect<'_>, name: &str) -> Result<Value, Fault> {
    host(name, Value::Null)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

fn pre_dispatch(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let purpose = effect(host, "purpose")?;
    if !purpose.as_str().is_some_and(validation::valid_purpose) {
        return failure(
            host,
            errors::REQUEST_INVALID,
            "Embedding purpose must be \"retrieval-query\" or \"retrieval-document\"",
            [],
        );
    }
    if effect(host, "itemCount")?.as_f64() == Some(0.0) {
        return failure(
            host,
            errors::REQUEST_INVALID,
            "Embedding request carries no input values",
            [],
        );
    }
    let empty = effect(host, "scanEmptyInput")?;
    if let Some(items) = empty.as_array().filter(|items| !items.is_empty()) {
        return failure(
            host,
            errors::REQUEST_INVALID,
            format!("Embedding input is empty at {} item(s)", items.len()),
            [("itemIndexes", empty)],
        );
    }
    let rejected = check_capabilities(host)?;
    if !rejected.is_null() {
        return Ok(rejected);
    }
    if effect(host, "compatible")? == Value::Bool(false) {
        let space = effect(host, "space")?;
        return failure(
            host,
            errors::SPACE_INCOMPATIBLE,
            "Expected embedding space is incompatible with the prepared call",
            [("space", space)],
        );
    }
    let limit = effect(host, "inputLimit")?;
    if request::token_limit_applies(number(&limit)) {
        let oversized = host("scanOversizeInput", limit.clone())?;
        if oversized.as_array().is_some_and(|items| !items.is_empty()) {
            let display = effect(host, "limitText")?;
            return failure(
                host,
                errors::INPUT_TOO_LARGE,
                format!(
                    "Embedding input exceeds the declared limit of {} tokens",
                    display.as_str().unwrap_or_default()
                ),
                [("itemIndexes", oversized), ("limit", limit)],
            );
        }
    }
    Ok(Value::Null)
}

fn check_capabilities(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let dimensions = effect(host, "dimensions")?;
    let width = (!dimensions.is_null()).then(|| number(&dimensions));
    let decision = request::request_capabilities(width, |fact| {
        Ok::<_, Fault>(host("capability", json!(fact as u32))? == Value::Bool(true))
    })?;
    match decision {
        CapabilityDecision::MalformedDimension => {
            return failure(
                host,
                errors::REQUEST_INVALID,
                "Embedding dimensions must be a positive integer",
                [],
            );
        }
        CapabilityDecision::UnsupportedDimension => {
            let display = effect(host, "dimensionText")?;
            return failure(
                host,
                errors::DIMENSIONS_UNSUPPORTED,
                format!(
                    "Embedding model does not support {} dimensions",
                    display.as_str().unwrap_or_default()
                ),
                [],
            );
        }
        CapabilityDecision::UnsupportedTruncation => {
            return failure(
                host,
                errors::TRUNCATION_UNSUPPORTED,
                "Provider route exposes no truncation parameter",
                [],
            );
        }
        CapabilityDecision::Accept => {}
    }
    Ok(Value::Null)
}

fn batch_result(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let vector_count = effect(host, "vectorCount")?;
    let item_count = effect(host, "itemCount")?;
    if !result::embedding_vector_number_matches(number(&vector_count), Some(number(&item_count))) {
        let count = effect(host, "vectorCountText")?;
        let expected = effect(host, "itemCountText")?;
        return failure(
            host,
            errors::VECTOR_COUNT_MISMATCH,
            format!(
                "Provider returned {} vectors for {} inputs",
                count.as_str().unwrap_or_default(),
                expected.as_str().unwrap_or_default()
            ),
            [],
        );
    }
    if !valid_indexes(host)? {
        return failure(
            host,
            errors::VECTOR_INDEX_INVALID,
            "Provider returned a duplicate, missing or out-of-range vector index",
            [],
        );
    }
    let values = check_values(host)?;
    if !values.is_null() {
        return Ok(values);
    }
    let width = check_width(host)?;
    if !width.is_null() {
        return Ok(width);
    }
    if effect(host, "rejectTruncation")? != Value::Bool(true) {
        return Ok(Value::Null);
    }

    effect(host, "startVectors")?;
    let mut positions = Vec::new();
    let mut position = 0;
    while effect(host, "nextVector")? == Value::Bool(true) {
        if effect(host, "truncated")? == Value::Bool(true) {
            positions.push(position);
        }
        position += 1;
    }
    if positions.is_empty() {
        return Ok(Value::Null);
    }
    let indexes = positions
        .into_iter()
        .map(|position| host("vectorIndexAt", json!(position)))
        .collect::<Result<Vec<_>, _>>()?;
    failure(
        host,
        errors::RESPONSE_MALFORMED,
        "Provider reported truncation although truncation was rejected",
        [("itemIndexes", json!(indexes))],
    )
}

fn valid_indexes(host: &mut Effect<'_>) -> Result<bool, Fault> {
    let expected = effect(host, "expectedIndexes")?;
    let expected: Vec<_> = expected.as_array().into_iter().flatten().map(number).collect();
    let mut actual = Vec::new();
    let read = (|| {
        effect(host, "startVectors")?;
        while effect(host, "nextVector")? == Value::Bool(true) {
            actual.push(number(&effect(host, "vectorIndex")?));
        }
        Ok(())
    })();
    let valid = validation::valid_vector_indexes(&expected, &actual);
    if valid {
        read?;
    }
    Ok(valid)
}

fn check_values(host: &mut Effect<'_>) -> Result<Value, Fault> {
    effect(host, "startVectors")?;
    while effect(host, "nextVector")? == Value::Bool(true) {
        if effect(host, "arrayValues")? != Value::Bool(true) {
            effect(host, "closeVectors")?;
            let index = effect(host, "vectorIndex")?;
            return failure(
                host,
                errors::RESPONSE_MALFORMED,
                "Provider returned a vector whose values are not an array",
                [("itemIndexes", json!([index]))],
            );
        }
        if effect(host, "finiteValues")? != Value::Bool(true) {
            effect(host, "closeVectors")?;
            let index = effect(host, "vectorIndex")?;
            return failure(
                host,
                errors::VECTOR_VALUE_INVALID,
                "Provider returned a vector containing a non-finite value",
                [("itemIndexes", json!([index]))],
            );
        }
    }
    Ok(Value::Null)
}

fn check_width(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let expected = effect(host, "dimensions")?;
    if expected.is_null() {
        return Ok(Value::Null);
    }
    effect(host, "startVectors")?;
    while effect(host, "nextVector")? == Value::Bool(true) {
        if number(&effect(host, "width")?) != number(&expected) {
            effect(host, "closeVectors")?;
            let width = effect(host, "widthText")?;
            let display = effect(host, "dimensionText")?;
            let index = effect(host, "vectorIndex")?;
            return failure(
                host,
                errors::VECTOR_DIMENSIONS_MISMATCH,
                format!(
                    "Provider returned a {}-dimensional vector, expected {}",
                    width.as_str().unwrap_or_default(),
                    display.as_str().unwrap_or_default()
                ),
                [("itemIndexes", json!([index])), ("limit", expected)],
            );
        }
    }
    Ok(Value::Null)
}

fn failure<const N: usize>(
    host: &mut Effect<'_>,
    code: &str,
    message: impl Into<String>,
    details: [(&str, Value); N],
) -> Result<Value, Fault> {
    let mut facts = effect(host, "route")?.as_object().cloned().unwrap_or_default();
    facts.extend(details.into_iter().map(|(key, value)| (key.into(), value)));
    Ok(json!({ "code": code, "message": message.into(), "facts": facts }))
}

fn error_options(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    for field in ["message", "code"] {
        if !input
            .get(field)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
        {
            return Err(Fault::new(
                "Error",
                format!("{} {field} must be a non-empty string", errors::NAME),
            ));
        }
    }
    for &(field, kind, _) in errors::FACTS {
        let value = effect(host, field)?;
        if value.is_null() {
            continue;
        }
        let (valid, requirement) = match kind {
            FactKind::Indexes => (
                value.as_array().is_some_and(|values| {
                    values.iter().all(|value| {
                        let value = number(value);
                        value >= 0.0 && value.fract() == 0.0
                    })
                }),
                "an array of non-negative integers",
            ),
            FactKind::Limit => (request::token_limit_applies(number(&value)), "a positive finite number"),
            FactKind::Text => (
                value.as_str().is_some_and(|text| !text.is_empty()),
                "a non-empty string",
            ),
        };
        if !valid {
            return Err(Fault::new(
                "Error",
                format!("{} {field} must be {requirement}", errors::NAME),
            ));
        }
    }
    Ok(Value::Null)
}
