use crate::{
    embedding::engine::{Call, Input, Limits, Profile, Purpose, Request, RetryPolicy, Settings, Truncation},
    execution::retry::RetryBackoff,
    js_json_utf16,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Packet {
    provider: String,
    model: String,
    purpose: Option<String>,
    dimensions: Option<f64>,
    width_supplied: bool,
    supported: Option<Vec<f64>>,
    token_limit: Option<f64>,
    truncation: String,
    concurrency: u32,
    retry: Option<Retry>,
    #[serde(default)]
    expected: crate::embedding::engine::ExpectedSpace,
    space: String,
    group: Option<String>,
    identity: Option<String>,
    scope: Option<String>,
    profile: Option<CacheProfile>,
    parts: Option<Vec<Vec<String>>>,
    bounds: [Option<f64>; 3],
    custom: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheProfile {
    model_identity: String,
    model_revision: Option<String>,
    dimensions: f64,
    document_recipe_revision: String,
    query_recipe_revision: String,
    profile_revision: String,
    post_processing: Option<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Retry {
    initial_delay_ms: f64,
    max_delay_ms: f64,
    jitter_ratio: f64,
    max_retries: Option<u64>,
    #[serde(default)]
    infinite: bool,
    retryable_codes: Option<Vec<String>>,
}

impl From<Retry> for RetryPolicy {
    fn from(input: Retry) -> Self {
        let backoff = RetryBackoff {
            initial_delay: input.initial_delay_ms,
            max_delay: input.max_delay_ms,
            jitter_ratio: input.jitter_ratio,
        };
        let limit = if input.infinite {
            Some(u64::MAX)
        } else {
            input.max_retries
        };
        Self::from_provider(backoff, input.retryable_codes, limit)
    }
}

fn text(value: String) -> String {
    String::from_utf16_lossy(&js_json_utf16::units(&value))
}

impl CacheProfile {
    fn populate(self, profile: &mut Profile) {
        profile.model_identity = text(self.model_identity);
        profile.model_revision = self.model_revision.map(text);
        profile.dimensions = self.dimensions;
        profile.document_recipe_revision = text(self.document_recipe_revision);
        profile.query_recipe_revision = text(self.query_recipe_revision);
        profile.profile_revision = text(self.profile_revision);
        profile.post_processing = self
            .post_processing
            .map(|(kind, revision)| (text(kind), text(revision)));
    }
}

pub(super) fn open(input: &str, bytes: &[u32]) -> Result<Call, super::EmbeddingError> {
    let packet: Packet = js_json_utf16::from_host(input).map_err(|_| super::invalid())?;
    let mut settings = Settings::new(packet.provider, packet.model);
    settings.dimensions = packet.width_supplied.then_some(packet.dimensions.unwrap_or(f64::NAN));
    settings.supported_dimensions = packet.supported;
    settings.max_input_tokens = packet.token_limit;
    settings.truncation = match packet.truncation.as_str() {
        "allow" => Truncation::Allow,
        _ => Truncation::Reject,
    };
    settings.concurrency = packet.concurrency;
    if let Some(retry) = packet.retry {
        settings.retry = retry.into();
    }
    settings.expected_space = packet.expected;
    settings.group = packet.group;
    if let Some(identity) = packet.identity {
        settings.profile.compatibility_identity = identity;
    }
    if let Some(profile) = packet.profile {
        profile.populate(&mut settings.profile);
    }
    settings.cache_scope = packet.scope.map(text);
    let [items, tokens, bytes_limit] = packet.bounds;
    settings.limits = Limits {
        items,
        tokens,
        bytes: bytes_limit,
    };
    let purpose = packet.purpose.as_deref().and_then(Purpose::parse);
    let request = Request {
        settings,
        purpose,
        space: Some(packet.space),
        custom_estimator: packet.custom,
    };
    let mut parts = packet.parts.unwrap_or_default().into_iter();
    let inputs = bytes
        .iter()
        .map(|&bytes| Input {
            bytes,
            parts: parts.next().unwrap_or_default().into_iter().map(text).collect(),
        })
        .collect();
    Call::new(request, inputs)
}
