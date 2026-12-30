use super::{EmbeddingEndpoint, EmbeddingSpec, ProviderError, Service, errors, openai, policy};
use crate::{
    embedding::engine::{Purpose, Truncation, VectorFacts, vectors},
    provider_gemini::embedding::policy as gemini,
    provider_http::put,
};
use policy::Fault;
use serde_json::{Value, json};

/// Logical positions and model settings for one embedding HTTP send.
pub struct Batch {
    /// Provider model id.
    pub model: String,
    /// Requested width, otherwise use the provider default.
    pub dimensions: Option<u32>,
    /// Purpose for this physical batch.
    pub purpose: Purpose,
    /// Whether the caller permits truncation.
    pub truncation: Truncation,
    /// Texts indexed by position in the original call.
    pub items: Vec<(u32, std::sync::Arc<str>)>,
}

/// An indexed, validated vector.
#[derive(serde::Deserialize)]
pub struct Row {
    /// Position in the logical call.
    pub index: u32,
    /// Coordinates after provider-specific processing.
    pub values: Vec<f64>,
}

/// Reported usage. Missing counters stay unknown.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    /// Input tokens, when present.
    pub input_tokens: Option<u64>,
    /// Total tokens, when present.
    pub total_tokens: Option<u64>,
}

/// Successful response from a single provider attempt.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    /// Provider request identifier from the response headers.
    pub provider_request_id: Option<String>,
    /// Vectors in response order.
    pub vectors: Vec<Row>,
    /// Known token counts only.
    pub usage: Option<Tokens>,
}

pub(super) struct Prepared {
    pub(super) path: String,
    pub(super) encoded: String,
    pub(super) decoder: Decoder,
}

pub(super) struct Decoder {
    batch: Value,
    dimensions: Option<u32>,
    profile: Option<Value>,
}

impl EmbeddingSpec {
    fn declaration(&self) -> Value {
        let mut declaration = json!(self);
        if let Some(parameter) = &self.purpose_parameter {
            put(
                &mut declaration,
                "purposeHandling",
                json!({"kind":"wire-parameter","parameter":parameter}),
            );
        }
        declaration
    }
}

impl EmbeddingEndpoint {
    fn catalog(&self, model: &str) -> Result<Value, Fault> {
        let mut declaration = if self.models.is_empty() && matches!(self.service, Service::Gemini) {
            gemini("embeddingCatalog", &Value::Null)?
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry.get("id").and_then(Value::as_str) == Some(model))
                .cloned()
                .unwrap_or_default()
        } else {
            self.models
                .iter()
                .find(|entry| entry.id == model)
                .map_or(Value::Null, EmbeddingSpec::declaration)
        };
        if declaration.is_null() {
            declaration = json!({"id":model});
        }
        policy::dispatch("embedding", &json!([self.provider(), declaration]), &mut |_, _| {
            Err(Fault::type_error(
                "Unexpected host effect for an owned embedding catalog",
            ))
        })
    }
}

impl Batch {
    fn packet(self, provider: &str) -> Value {
        let items = self
            .items
            .iter()
            .map(|(index, text)| json!({"index":index,"contentParts":[{"type":"text","text":text.as_ref()}]}))
            .collect::<Vec<_>>();
        let truncation = match self.truncation {
            Truncation::Allow => "allow",
            Truncation::Reject => "reject",
        };
        let mut batch = json!({"model":self.model,"provider":provider,"purpose":self.purpose.name(),
            "truncation":truncation,"items":items});
        if let Some(width) = self.dimensions {
            put(&mut batch, "dimensions", json!(width));
        }
        batch
    }

    pub(super) fn prepare(self, options: &EmbeddingEndpoint) -> Result<Prepared, Fault> {
        let model = options.catalog(&self.model)?;
        let dimensions = self.dimensions;
        let mut batch = self.packet(options.provider());
        let (wire, profile, encoded) = match options.service {
            Service::OpenAi => {
                let supported = model.pointer("/dimensions/state").and_then(Value::as_str) == Some("supported");
                put(&mut batch, "supportsDimensions", json!(supported));
                let wire = openai::body(&batch)?;
                let encoded = string(&wire, "encoded")?;
                (wire, None, encoded)
            }
            Service::Gemini => {
                let wire = gemini("embeddingRequest", &json!({"batch":batch,"model":model}))?;
                let profile = gemini(
                    "embeddingProfile",
                    &json!({"model":model,"base":{"dimensions":dimensions}}),
                )?;
                let encoded = wire
                    .get("body")
                    .ok_or_else(|| Fault::type_error("Missing embedding body"))?
                    .to_string();
                (wire, Some(profile), encoded)
            }
        };
        let path = string(&wire, "path")?;
        Ok(Prepared {
            path,
            encoded,
            decoder: Decoder {
                batch,
                dimensions,
                profile,
            },
        })
    }
}

fn string(wire: &Value, name: &str) -> Result<String, Fault> {
    wire.get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Fault::type_error("Incomplete embedding request"))
}

impl Decoder {
    pub(super) fn decode(self, response: Value) -> Result<Reply, ProviderError> {
        if let Some(profile) = self.profile {
            let mut received = json!({"payload":response.get("body")});
            if let Some(id) = response.get("providerRequestId").filter(|id| id.is_string()) {
                put(&mut received, "providerRequestId", id.clone());
            }
            let raw = gemini("embeddingResponse", &json!({"received":received,"batch":self.batch}))
                .map_err(Fault::embedding)?;
            let checked = parse(raw.clone())?;
            let facts = checked
                .vectors
                .iter()
                .map(|row| VectorFacts::read(row.index, &row.values, false))
                .collect::<Vec<_>>();
            vectors(&facts, self.dimensions.map(f64::from), Truncation::Reject).map_err(|issue| {
                let mut error = ProviderError::new(issue.code(), issue.to_string());
                error.item_indexes = issue.item_indexes().to_vec();
                error
            })?;
            let normalized =
                gemini("embeddingNormalize", &json!({"result":raw,"profile":profile})).map_err(Fault::embedding)?;
            return parse(normalized);
        }
        parse(openai::batch_response(&self.batch, &response).map_err(Fault::embedding)?)
    }
}

fn parse(response: Value) -> Result<Reply, ProviderError> {
    serde_json::from_value(response)
        .map_err(|_| ProviderError::new(errors::RESPONSE_MALFORMED, "Invalid embedding vector or token count"))
}
