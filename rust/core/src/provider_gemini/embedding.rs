use crate::provider_http::policy::Fault;
use serde_json::{Map, Value, json};

pub(super) fn policy(operation: &str, input: &Value) -> Result<Value, Fault> {
    match operation {
        "embeddingRequest" => request(input),
        "embeddingResponse" => response(input),
        "embeddingNormalize" => Ok(normalize(input)),
        "embeddingProfile" => Ok(profile(input)),
        "embeddingCatalog" => Ok(json!([{
            "id": "gemini-embedding-001", "name": "Gemini Embedding 001",
            "description": "Gemini text embedding with selectable output dimensionality.",
            "dimensions": [3072, 1536, 768], "defaultDimensions": 3072, "maxInputTokens": 2048,
            "maxBatchItems": 100, "purposeHandling": { "kind": "wire-parameter", "parameter": "taskType" },
            "compatibilityIdentity": "google:gemini-embedding-001"
        }])),
        _ => Err(Fault::type_error("Unknown Gemini provider operation")),
    }
}

fn fault(batch: &Value, code: &'static str, message: impl Into<String>, index: Option<&Value>) -> Fault {
    let mut details = json!({ "provider": batch.get("provider"), "model": batch.get("model") });
    if let (Some(details), Some(index)) = (details.as_object_mut(), index) {
        details.insert("itemIndexes".into(), json!([index]));
    }
    Fault::new("EmbeddingError", message).with_details(code, details)
}

fn supported<'a>(model: &'a Value, key: &str) -> Option<&'a Value> {
    let field = model.get(key)?;
    (field.get("state")?.as_str()? == "supported")
        .then(|| field.get("value"))
        .flatten()
}

fn request(input: &Value) -> Result<Value, Fault> {
    let batch = input.get("batch").unwrap_or(&Value::Null);
    let model = input.get("model").unwrap_or(&Value::Null);
    if batch.get("truncation").and_then(Value::as_str) == Some("allow") {
        return Err(fault(
            batch,
            crate::embedding::errors::TRUNCATION_UNSUPPORTED,
            "Gemini batchEmbedContents exposes no truncation parameter",
            None,
        ));
    }
    let model_id = batch.get("model").and_then(Value::as_str).unwrap_or_default();
    let model_id = model_id.strip_prefix("models/").unwrap_or(model_id);
    let parameter = supported(model, "purposeHandling")
        .filter(|value| value.get("kind").and_then(Value::as_str) == Some("wire-parameter"))
        .and_then(|value| value.get("parameter"))
        .and_then(Value::as_str);
    let task = match batch.get("purpose").and_then(Value::as_str) {
        Some("retrieval-document") => Some("RETRIEVAL_DOCUMENT"),
        Some("retrieval-query") => Some("RETRIEVAL_QUERY"),
        _ => None,
    };
    let requests: Vec<_> = array(batch.get("items"))
        .iter()
        .map(|item| {
            let parts: Vec<_> = array(item.get("contentParts"))
                .iter()
                .map(|part| {
                    part.get("text")
                        .map_or_else(|| json!({}), |text| json!({ "text": text }))
                })
                .collect();
            let mut fields = Map::from_iter([
                ("model".into(), json!(format!("models/{model_id}"))),
                ("content".into(), json!({ "parts": parts })),
            ]);
            if let (Some(parameter), Some(task)) = (parameter, task) {
                fields.insert(parameter.into(), json!(task));
            }
            if let Some(width) = batch
                .get("dimensions")
                .filter(|_| supported(model, "dimensions").is_some())
            {
                fields.insert("outputDimensionality".into(), width.clone());
            }
            Value::Object(fields)
        })
        .collect();
    Ok(
        json!({ "modelId": model_id, "path": format!("/models/{}:batchEmbedContents", encode(model_id)),
        "body": { "requests": requests } }),
    )
}

fn encode(input: &str) -> String {
    use std::fmt::Write;
    let mut output = String::new();
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            output.push(char::from(byte));
        } else {
            let _ = write!(output, "%{byte:02X}");
        }
    }
    output
}

fn array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn response(input: &Value) -> Result<Value, Fault> {
    let batch = input.get("batch").unwrap_or(&Value::Null);
    let received = input.get("received").unwrap_or(&Value::Null);
    let malformed = |message, index| fault(batch, crate::embedding::errors::RESPONSE_MALFORMED, message, index);
    let payload = received
        .get("payload")
        .filter(|value| value.is_object() || value.is_array())
        .ok_or_else(|| malformed("Gemini response is not a JSON object", None))?;
    let embeddings = payload
        .get("embeddings")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("Gemini response carries no embeddings array", None))?;
    let items = array(batch.get("items"));
    if embeddings.len() != items.len() {
        return Err(fault(
            batch,
            crate::embedding::errors::VECTOR_COUNT_MISMATCH,
            format!(
                "Gemini returned {} embeddings for {} inputs",
                embeddings.len(),
                items.len()
            ),
            None,
        ));
    }
    let mut vectors = Vec::new();
    for (embedding, item) in embeddings.iter().zip(items) {
        let index = item.get("index");
        if !embedding.is_object() && !embedding.is_array() {
            return Err(malformed("Gemini embedding entry is not an object", index));
        }
        let values = embedding
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(|| malformed("Gemini embedding entry carries no values array", index))?;
        vectors.push(json!({ "index": index, "values": values }));
    }
    let mut result = Map::from_iter([("vectors".into(), json!(vectors))]);
    if let Some(id) = received.get("providerRequestId") {
        result.insert("providerRequestId".into(), id.clone());
    }
    Ok(Value::Object(result))
}

fn profile(input: &Value) -> Value {
    let model = input.get("model").unwrap_or(&Value::Null);
    let mut result = input
        .get("base")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let dimensions = result.get("dimensions").and_then(Value::as_f64).unwrap_or_default();
    let renormalize = supported(model, "defaultDimensions")
        .and_then(Value::as_f64)
        .is_some_and(|native| dimensions > 0.0 && dimensions < native);
    let identity = supported(model, "compatibilityIdentity").cloned().unwrap_or_else(|| {
        json!(format!(
            "google:{}",
            model.get("id").and_then(Value::as_str).unwrap_or_default()
        ))
    });
    result.insert("compatibilityIdentity".into(), identity);
    let normalization = if renormalize {
        result.insert(
            "postProcessing".into(),
            json!({ "kind": "l2-renormalize", "revision": "1" }),
        );
        json!("unit-l2")
    } else {
        supported(model, "normalization")
            .cloned()
            .unwrap_or_else(|| json!("unknown"))
    };
    result.insert("normalization".into(), normalization);
    for key in ["documentRecipeRevision", "queryRecipeRevision"] {
        let revision = input
            .get("request")
            .and_then(|request| request.get(key))
            .filter(|value| !value.is_null())
            .cloned()
            .unwrap_or_else(|| json!("1"));
        result.insert(key.into(), revision);
    }
    Value::Object(result)
}

fn normalize(input: &Value) -> Value {
    let mut result = input.get("result").cloned().unwrap_or_default();
    let kind = input
        .get("profile")
        .and_then(|profile| profile.get("postProcessing"))
        .and_then(|processing| processing.get("kind"))
        .and_then(Value::as_str);
    if kind == Some("l2-renormalize")
        && let Some(vectors) = result.get_mut("vectors").and_then(Value::as_array_mut)
    {
        for vector in vectors {
            normalize_vector(vector);
        }
    }
    result
}

fn normalize_vector(vector: &mut Value) {
    let Some(values) = vector.get_mut("values").and_then(Value::as_array_mut) else {
        return;
    };
    let norm = values
        .iter()
        .filter_map(Value::as_f64)
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    if norm.is_finite() && norm != 0.0 {
        for value in values {
            if let Some(number) = value.as_f64() {
                *value = json!(number / norm);
            }
        }
    }
}
