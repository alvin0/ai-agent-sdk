use super::{EmbeddingError, RetryPolicy};
use crate::embedding::{EmbeddingBatchPlanner, cache, defaults, profile, usable_limit};

/// Retrieval recipe to use for all items in one logical call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    /// Embed a search query.
    RetrievalQuery,
    /// Embed documents to search.
    RetrievalDocument,
}

impl Purpose {
    /// Parse a purpose passed by a binding.
    pub fn parse(value: &str) -> Option<Self> {
        [Self::RetrievalQuery, Self::RetrievalDocument]
            .into_iter()
            .find(|purpose| purpose.name() == value)
    }

    /// Stable provider vocabulary.
    pub fn name(self) -> &'static str {
        match self {
            Self::RetrievalQuery => "retrieval-query",
            Self::RetrievalDocument => "retrieval-document",
        }
    }
}

/// Whether the provider may shorten the input.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Truncation {
    /// Treat reported truncation as a protocol failure.
    #[default]
    Reject,
    /// Report a warning for every affected batch.
    Allow,
}

/// Optional bounds on one physical request.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    /// Maximum number of items.
    pub items: Option<f64>,
    /// Maximum estimated token count.
    pub tokens: Option<f64>,
    /// Maximum UTF-8 bytes.
    pub bytes: Option<f64>,
}

impl Limits {
    /// Resolve each usable override, then catalog declaration, then fallback.
    pub fn resolve(self, catalog: Self) -> [f64; 3] {
        let overrides = [self.items, self.tokens, self.bytes];
        let declared = [catalog.items, catalog.tokens, catalog.bytes];
        let mut result = [0.0; 3];
        for ((out, (requested, default)), (_, _, fallback)) in result
            .iter_mut()
            .zip(overrides.into_iter().zip(declared))
            .zip(defaults::BATCH_LIMITS)
        {
            *out = requested
                .filter(|v| usable_limit(*v))
                .or_else(|| default.filter(|v| usable_limit(*v)))
                .unwrap_or_else(|| f64::from(*fallback));
        }
        result
    }

    pub(super) fn planner(self, catalog: Self) -> Result<EmbeddingBatchPlanner, EmbeddingError> {
        let [items, tokens, bytes] = self.resolve(catalog);
        EmbeddingBatchPlanner::new(items, tokens, bytes).map_err(|e| EmbeddingError::Configuration(e.to_string()))
    }
}

/// Model metadata that affects comparability and cache identity.
#[derive(Clone, Debug)]
pub struct Profile {
    /// Route and model identity.
    pub model_identity: String,
    /// Revision of model weights, when declared.
    pub model_revision: Option<String>,
    /// Actual width, zero if the provider has no default.
    pub dimensions: f64,
    /// Vector representation.
    pub representation: String,
    /// Provider normalization declaration.
    pub normalization: String,
    /// Post-processing kind and revision.
    pub post_processing: Option<(String, String)>,
    /// Document recipe version.
    pub document_recipe_revision: String,
    /// Query recipe version.
    pub query_recipe_revision: String,
    /// Provider statement of vector comparability.
    pub compatibility_identity: String,
    /// Version of the profile itself.
    pub profile_revision: String,
}

impl Profile {
    /// Profile of an unlisted model with no declared capabilities.
    pub fn new(provider: &str, model: &str) -> Self {
        let identity = format!("{provider}:{model}");
        Self {
            model_identity: identity.clone(),
            compatibility_identity: identity,
            dimensions: 0.0,
            model_revision: None,
            representation: "dense-float32".into(),
            normalization: "unknown".into(),
            post_processing: None,
            document_recipe_revision: "1".into(),
            query_recipe_revision: "1".into(),
            profile_revision: "1".into(),
        }
    }

    /// Canonical space identifier. Recipe revisions affect keys only.
    pub fn space(&self) -> String {
        let dimensions = ryu_js::Buffer::new().format(self.dimensions).to_owned();
        let (kind, revision) = self
            .post_processing
            .as_ref()
            .map_or(("none", None), |(kind, revision)| {
                (kind.as_str(), Some(revision.as_str()))
            });
        profile::canonical_space(
            [
                &self.compatibility_identity,
                &dimensions,
                &self.representation,
                &self.normalization,
                kind,
                &self.profile_revision,
            ],
            revision,
        )
    }

    /// Derive a scoped digest of the effective text parts.
    pub fn cache_key(&self, scope: &str, purpose: Purpose, parts: &[String]) -> String {
        let recipe = match purpose {
            Purpose::RetrievalQuery => &self.query_recipe_revision,
            Purpose::RetrievalDocument => &self.document_recipe_revision,
        };
        let (kind, revision) = self
            .post_processing
            .as_ref()
            .map_or(("", ""), |(kind, revision)| (kind.as_str(), revision.as_str()));
        let dimensions = ryu_js::Buffer::new().format(self.dimensions).to_owned();
        let fields = [
            scope,
            &self.model_identity,
            self.model_revision.as_deref().unwrap_or("none"),
            &self.profile_revision,
            purpose.name(),
            recipe,
            &dimensions,
            kind,
            revision,
        ];
        cache::digest(fields, parts.iter().map(|text| ("text", text.as_str())))
    }
}

/// Space constraint checked before issuing any physical send.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(untagged)]
pub enum ExpectedSpace {
    /// No constraint was supplied.
    #[default]
    #[serde(skip)]
    Any,
    /// A caller supplied this space id.
    Id(String),
    /// The caller provided null instead of a space id.
    Invalid,
}

/// One fully captured provider generation and user preferences.
#[derive(Clone, Debug)]
pub struct Settings {
    /// Provider route.
    pub provider: String,
    /// Requested model.
    pub model: String,
    /// Width explicitly required by the caller.
    pub dimensions: Option<f64>,
    /// Supported widths, absent when unknown.
    pub supported_dimensions: Option<Vec<f64>>,
    /// Declared per-item token limit.
    pub max_input_tokens: Option<f64>,
    /// Truncation preference.
    pub truncation: Truncation,
    /// Whether the route explicitly rejects truncation.
    pub truncation_unsupported: bool,
    /// Options from the caller.
    pub limits: Limits,
    /// Defaults from the provider.
    pub catalog: Limits,
    /// Per-call number of live tickets.
    pub concurrency: u32,
    /// Retry options shared by the batches.
    pub retry: RetryPolicy,
    /// Captured provider profile.
    pub profile: Profile,
    /// Required space, if any.
    pub expected_space: ExpectedSpace,
    /// Required fallback group identity.
    pub group: Option<String>,
    /// Cache isolation scope. Absent disables caching.
    pub cache_scope: Option<String>,
}

impl Settings {
    /// Start with conservative defaults for an unlisted model.
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        let provider = provider.into();
        let model = model.into();
        Self {
            profile: Profile::new(&provider, &model),
            provider,
            model,
            dimensions: None,
            supported_dimensions: None,
            max_input_tokens: None,
            truncation: Truncation::Reject,
            truncation_unsupported: false,
            limits: Limits::default(),
            catalog: Limits::default(),
            concurrency: 4,
            retry: RetryPolicy::default(),
            expected_space: ExpectedSpace::Any,
            group: None,
            cache_scope: None,
        }
    }

    /// Apply the user width over the declared default before deriving a space.
    pub fn resolve_profile(&mut self) {
        if let Some(width) = self.dimensions {
            self.profile.dimensions = width;
        }
    }

    /// Validate fixed options before admitting any requests.
    pub fn validate(&self) -> Result<(), EmbeddingError> {
        for (key, value) in [("provider", &self.provider), ("model", &self.model)] {
            if value.is_empty() {
                return Err(EmbeddingError::Configuration(format!(
                    "embedding handle requires a non-empty `{key}`"
                )));
            }
        }
        if self.concurrency == 0 {
            return Err(EmbeddingError::Configuration(
                "embedding concurrency must be a positive integer".into(),
            ));
        }
        if self.cache_scope.as_ref().is_some_and(String::is_empty) {
            return Err(EmbeddingError::Configuration(
                "Embedding cache requires a non-empty `scope`; there is no default security scope".into(),
            ));
        }
        self.retry.validate()
    }
}
