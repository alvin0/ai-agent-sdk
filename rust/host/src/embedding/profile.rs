//! Borrow the exact model and recipe identities used for cache partitioning.
use super::EmbeddingModel;

/// Immutable view of the model's vector space and cache identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmbeddingProfile<'a> {
    /// Provider and model, separated by a colon.
    pub model_identity: &'a str,
    /// Declared weights revision. Absent by default.
    pub model_revision: Option<&'a str>,
    /// Width when the builder declares it.
    pub dimensions: Option<u32>,
    /// Vector encoding. Defaults to dense-float32.
    pub representation: &'a str,
    /// Declared normalization. Defaults to unknown.
    pub normalization: &'a str,
    /// Transformation and version. Absent by default.
    pub post_processing: Option<(&'a str, &'a str)>,
    /// Document recipe version. Defaults to 1.
    pub document_recipe_revision: &'a str,
    /// Query recipe version. Defaults to 1.
    pub query_recipe_revision: &'a str,
    /// Provider's compatibility statement. Defaults to the model identity.
    pub compatibility_identity: &'a str,
    /// Vector space version. Defaults to 1.
    pub profile_revision: &'a str,
}

impl EmbeddingModel {
    /// Inspect the identity used to partition this model's cache.
    pub fn profile(&self) -> EmbeddingProfile<'_> {
        let source = &self.settings.profile;
        EmbeddingProfile {
            model_identity: &source.model_identity,
            model_revision: source.model_revision.as_deref(),
            dimensions: self.dimensions,
            representation: &source.representation,
            normalization: &source.normalization,
            post_processing: source
                .post_processing
                .as_ref()
                .map(|(kind, revision)| (kind.as_str(), revision.as_str())),
            document_recipe_revision: &source.document_recipe_revision,
            query_recipe_revision: &source.query_recipe_revision,
            compatibility_identity: &source.compatibility_identity,
            profile_revision: &source.profile_revision,
        }
    }
}
