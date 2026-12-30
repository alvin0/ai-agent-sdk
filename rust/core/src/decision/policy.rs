//! Validate adapter answers and gate the evidence supplied with them.
use super::{
    TextMode,
    client::failure,
    gates::gate,
    input, result,
    types::{Answer, Decision, Failure, Report},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

/// The producer of a confidence estimate or probability distribution.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceSource {
    /// Native model-provider probabilities.
    Provider,
    /// Probabilities derived from log probabilities of tokens.
    TokenLogprobs,
    /// Confidence supplied in a model-generated response.
    ModelGenerated,
}

/// Why an answer did not pass a gate.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Abstention {
    /// A required probability or confidence was not reported.
    MissingEvidence,
    /// The evidence came from a source outside the permitted set.
    UntrustedEvidence,
    /// The selected evidence did not meet the configured threshold.
    BelowThreshold,
}

/// Outcome of applying an evidence policy.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Gated<T> {
    /// The selected answer met the configured thresholds.
    Accepted {
        /// Admitted choice id or boolean value.
        value: T,
    },
    /// The caller should seek further evidence.
    Abstained {
        /// Reason for abstaining.
        reason: Abstention,
    },
}

/// Thresholds for a choice. Set at least one threshold before applying the policy.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceGatePolicy {
    #[serde(skip_serializing_if = "Option::is_none")]
    min_probability: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_margin: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_confidence: Option<f64>,
    allowed_sources: Option<Vec<EvidenceSource>>,
}

impl ChoiceGatePolicy {
    /// Require at least this probability for the selected label. Disabled by default.
    pub fn probability(mut self, min: f64) -> Self {
        self.min_probability = Some(min);
        self
    }
    /// Require a lead over the strongest competitor. Disabled by default.
    pub fn margin(mut self, min: f64) -> Self {
        self.min_margin = Some(min);
        self
    }
    /// Require a confidence estimate. Disabled by default.
    pub fn confidence(mut self, min: f64) -> Self {
        self.min_confidence = Some(min);
        self
    }
    /// Replace the permitted sources. Defaults to provider evidence only.
    pub fn sources(mut self, sources: impl IntoIterator<Item = EvidenceSource>) -> Self {
        self.allowed_sources = Some(sources.into_iter().collect());
        self
    }
}

/// Inclusive probability thresholds with an abstention interval between them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BooleanGatePolicy {
    false_max: f64,
    true_min: f64,
    allowed_sources: Option<Vec<EvidenceSource>>,
}
impl BooleanGatePolicy {
    /// Set the upper limit for false and lower limit for true. Both are required.
    pub fn new(false_max: f64, true_min: f64) -> Self {
        Self {
            false_max,
            true_min,
            allowed_sources: None,
        }
    }
    /// Replace the permitted sources. Defaults to provider evidence only.
    pub fn sources(mut self, sources: impl IntoIterator<Item = EvidenceSource>) -> Self {
        self.allowed_sources = Some(sources.into_iter().collect());
        self
    }
}

fn apply<T: DeserializeOwned>(op: &str, answer: &Answer, policy: &impl Serialize) -> Result<Gated<T>, Failure> {
    let row = gate(op, &json!(answer), &json!(policy)).map_err(failure)?;
    serde_json::from_value(row).map_err(|_| Failure::invalid("Invalid gate outcome"))
}

/// Check a choice against the specified evidence constraints.
pub fn gate_choice(answer: &Answer, policy: &ChoiceGatePolicy) -> Result<Gated<String>, Failure> {
    if !matches!(answer, Answer::Choice { .. }) {
        return Err(Failure::invalid("Expected a choice answer"));
    }
    apply("choiceGate", answer, policy)
}

/// Accept true or false when probability evidence supports that answer.
pub fn gate_boolean(answer: &Answer, policy: &BooleanGatePolicy) -> Result<Gated<bool>, Failure> {
    if !matches!(answer, Answer::Boolean { .. }) {
        return Err(Failure::invalid("Expected a boolean answer"));
    }
    apply("booleanGate", answer, policy)
}

/// Implement a decision adapter without requiring a JavaScript runtime.
/// The adapter supplies one report for all questions.
pub trait DecisionAdapter: Send + Sync {
    /// Evaluate a validated, immutable request.
    fn decide(&self, request: &Decision) -> impl Future<Output = Result<Report, Failure>> + Send;
}

fn validate_output(request: &Decision, report: Report) -> Result<Report, Failure> {
    let packet = json!(request);
    result::validate(
        &json!(report),
        super::get(&packet, "questions"),
        false,
        TextMode::Unicode,
    )
    .map_err(failure)?;
    Ok(report)
}

/// Check questions, answer ids, options, distributions, score expectations and usage.
pub fn validate_decision_result(request: &Decision, report: Report) -> Result<Report, Failure> {
    input::validate(&json!(request), TextMode::Unicode).map_err(failure)?;
    validate_output(request, report)
}

/// Reject invalid inputs before dispatch, then validate the adapter's report.
pub async fn evaluate_decision(adapter: &impl DecisionAdapter, request: &Decision) -> Result<Report, Failure> {
    input::validate(&json!(request), TextMode::Unicode).map_err(failure)?;
    validate_output(request, adapter.decide(request).await?)
}
