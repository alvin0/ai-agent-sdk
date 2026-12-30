//! Public question, answer and attempt types for decision providers.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A question with an independently validated answer.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Question {
    /// Select one named option.
    Choice {
        /// Natural-language or structured prompt.
        instructions: Value,
        /// Option ids and their optional descriptions.
        options: serde_json::Map<String, Value>,
    },
    /// Expected score over levels ordered from lowest to highest.
    Score {
        /// What to rate.
        instructions: Value,
        /// Descriptions of levels, in order, starting at zero.
        levels: Vec<Value>,
    },
    /// A yes/no question.
    Boolean {
        /// Predicate to evaluate.
        instructions: Value,
        /// Optional descriptions of the two cases.
        #[serde(skip_serializing_if = "Option::is_none")]
        criteria: Option<BooleanCriteria>,
    },
}

/// Descriptions in the same order as the two boolean alternatives on the wire.
#[derive(Serialize)]
pub struct BooleanCriteria {
    /// Positive case.
    #[serde(rename = "true")]
    pub yes: Value,
    /// Negative case.
    #[serde(rename = "false")]
    pub no: Value,
}

impl Question {
    /// Construct a multiple-choice question. TypeSafe supports 2 to 255 options.
    pub fn choice<K: Into<String>, V: Into<Value>>(
        instructions: impl Into<Value>,
        options: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        let options = options.into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        Self::Choice {
            instructions: instructions.into(),
            options,
        }
    }
    /// Rate the prompt on the given scale. TypeSafe supports 2 to 10 levels.
    pub fn score<V: Into<Value>>(instructions: impl Into<Value>, levels: impl IntoIterator<Item = V>) -> Self {
        Self::Score {
            instructions: instructions.into(),
            levels: levels.into_iter().map(Into::into).collect(),
        }
    }
    /// Ask a yes/no question without extra criteria.
    pub fn boolean(instructions: impl Into<Value>) -> Self {
        Self::Boolean {
            instructions: instructions.into(),
            criteria: None,
        }
    }
    /// Supply both criteria for a boolean question. Other question kinds are unchanged.
    pub fn criteria(mut self, yes: impl Into<Value>, no: impl Into<Value>) -> Self {
        if let Self::Boolean { criteria, .. } = &mut self {
            *criteria = Some(BooleanCriteria {
                yes: yes.into(),
                no: no.into(),
            });
        }
        self
    }
}

/// Input to a single decision, with an optional per-request deadline.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    /// Model id sent to the service.
    pub model: String,
    /// Shared context for this set of questions.
    pub state: Value,
    /// Question ids are unique within the request.
    #[serde(serialize_with = "ordered")]
    questions: Vec<(String, Question)>,
    /// Optional stricter timeout in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u32>,
    /// Optional W3C trace parent for the physical attempt.
    #[serde(skip)]
    pub traceparent: Option<String>,
}

fn ordered<S: serde::Serializer>(rows: &[(String, Question)], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_map(rows.iter().map(|(name, question)| (name, question)))
}

impl Decision {
    /// Start with no questions, trace context or deadline override.
    pub fn new(model: impl Into<String>, state: impl Into<Value>) -> Self {
        Self {
            model: model.into(),
            state: state.into(),
            questions: Vec::new(),
            timeout_ms: None,
            traceparent: None,
        }
    }
    /// Add one named question. Reject duplicates without replacing the original.
    pub fn ask(&mut self, id: impl Into<String>, question: Question) -> Result<(), Failure> {
        let id = id.into();
        if self.questions.iter().any(|(key, _)| key == &id) {
            return Err(Failure::invalid("Duplicate question id"));
        }
        self.questions.push((id, question));
        Ok(())
    }

    /// Submitted questions in insertion order.
    pub fn questions(&self) -> &[(String, Question)] {
        &self.questions
    }
}

/// A decision error. HTTP status and request id are optional for local failures.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    /// Stable SDK error code.
    pub code: String,
    /// Sanitized error description.
    pub message: String,
    /// HTTP status on refusal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Provider request identifier if supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Suggested delay before a retry, in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_retry_after_ms: Option<u64>,
}

impl Failure {
    pub(crate) fn invalid(message: &str) -> Self {
        Self {
            code: "INVALID_REQUEST".into(),
            message: message.into(),
            status: None,
            request_id: None,
            provider_retry_after_ms: None,
        }
    }
    /// Report an unavailable host effect without leaking a credential.
    pub fn transport(message: &str) -> Self {
        Self {
            code: "TRANSPORT".into(),
            ..Self::invalid(message)
        }
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Failure {}

/// Evidence preserved alongside a decision.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    /// Individual outcome probabilities when reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probabilities: Option<BTreeMap<String, f64>>,
    /// Source of the reported probabilities.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probability_source: Option<String>,
    /// Confidence estimate when supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

/// Validated answer with its provider evidence.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Answer {
    /// One of the configured options.
    Choice {
        /// Selected option id.
        choice: String,
        /// Optional provider probabilities and confidence.
        #[serde(flatten)]
        evidence: Evidence,
    },
    /// Expected index on the scale.
    Score {
        /// Validated ordinal value.
        score: f64,
        /// Evidence from the service.
        #[serde(flatten)]
        evidence: Evidence,
    },
    /// True or false.
    Boolean {
        /// Selected truth value.
        value: bool,
        /// Estimated probability of true, if reported.
        #[serde(rename = "probabilityTrue", skip_serializing_if = "Option::is_none")]
        probability_true: Option<f64>,
        /// Available evidence.
        #[serde(flatten)]
        evidence: Evidence,
    },
}

/// Usage may be reported even when a later answer check fails.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// Input tokens if supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    /// Output tokens if supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
}

/// Result of validating every requested answer.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Model identifier in the response.
    pub model: String,
    /// One answer per question id.
    pub answers: BTreeMap<String, Answer>,
    /// Token counts when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// Identifier in the response headers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_request_id: Option<String>,
}

/// Facts recorded before the transport starts.
#[derive(Debug, Serialize, Deserialize)]
pub struct Start {
    /// Deployment name.
    pub provider: String,
    /// Requested model.
    pub model: String,
    /// HTTP method.
    pub method: String,
    /// URL origin, without user data or path.
    pub origin: String,
}

/// Sanitized failure attributed to a physical attempt.
#[derive(Debug, Serialize, Deserialize)]
pub struct AttemptError {
    /// Public error class.
    #[serde(rename = "type")]
    pub kind: String,
    /// Code associated with the refusal.
    pub code: String,
    /// Public failure message.
    pub message: String,
}

/// Facts recorded on closing a physical attempt.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct End {
    /// Terminal state.
    pub status: String,
    /// Whether a request was sent.
    pub dispatch_state: String,
    /// HTTP status if a response arrived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    /// Server-assigned identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_request_id: Option<String>,
    /// Final token counts if supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reported: Option<Usage>,
    /// Whether final usage was observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_final: Option<bool>,
    /// Failure description, absent on success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<AttemptError>,
}

/// A physical send with a matched start and end.
pub struct Attempt {
    /// Target and route.
    pub start: Start,
    /// Final disposition and usage.
    pub end: End,
}

/// Decision and its physical attempt, if admitted.
pub struct Evaluation {
    /// Validated answers or the first failure.
    pub result: Result<Report, Failure>,
    /// No attempt when local validation prevented dispatch.
    pub attempt: Option<Attempt>,
}
