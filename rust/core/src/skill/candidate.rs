//! Validation errors for candidates, shared with diagnostics from skill discovery.
use super::sdk::{SkillError, SkillSummary};
use super::{definition, validation};
use serde::Serialize;
use serde_json::json;
use std::fmt;

/// Stable reason for refusing a skill candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillCandidateRejectionReason {
    /// The record or one of its origin labels was invalid.
    CandidateInvalid,
    /// The id was invalid.
    IdInvalid,
    /// The name was invalid.
    NameInvalid,
    /// The description was invalid.
    DescriptionInvalid,
    /// The selection hint was invalid.
    TriggerInvalid,
    /// The instructions were invalid.
    InstructionsInvalid,
    /// The invocation policy was invalid.
    InvocationInvalid,
    /// The candidate came from another provider.
    ProviderMismatch,
    /// The provider locator was invalid.
    LocatorInvalid,
    /// The catalog already contained this id.
    DuplicateId,
    /// The provider or catalog reached the count limit.
    CandidateLimit,
    /// The serialized catalog would exceed its byte limit.
    CatalogByteLimit,
}

/// A typed rejection of a provider's discovery record.
#[derive(Debug)]
pub struct SkillCandidateValidationError {
    /// Machine-readable cause.
    pub reason: SkillCandidateRejectionReason,
    message: String,
}

impl fmt::Display for SkillCandidateValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for SkillCandidateValidationError {}

impl SkillCandidateValidationError {
    pub(crate) fn new(reason: SkillCandidateRejectionReason, message: String) -> Self {
        Self { reason, message }
    }

    pub(super) fn mismatch(id: &str, actual: &str, expected: &str) -> Self {
        Self::new(
            SkillCandidateRejectionReason::ProviderMismatch,
            format!("skill '{id}' declares provider '{actual}', expected '{expected}'"),
        )
    }
}

impl SkillSummary {
    /// Validate a candidate and its ownership before catalog admission.
    pub fn validate_candidate_for(&self, provider: &str) -> Result<(), SkillCandidateValidationError> {
        let label = format!("skill from provider '{provider}'");
        validation::dispatch("identity", &json!({"id":self.id,"label":label})).map_err(|fault| {
            SkillCandidateValidationError::new(SkillCandidateRejectionReason::IdInvalid, SkillError::fault(fault).0)
        })?;
        for (key, max, reason) in definition::candidate_fields() {
            let value = match key {
                "name" => Some(&self.name),
                "description" => Some(&self.description),
                "source" => Some(&self.source),
                "provider" => Some(&self.provider),
                _ => self.when_to_use.as_ref(),
            };
            if let Some(value) = value {
                super::sdk::check(&self.id, key, value, Some(max))
                    .map_err(|error| SkillCandidateValidationError::new(reason, error.0))?;
            }
        }
        if self.provider != provider {
            return Err(SkillCandidateValidationError::mismatch(
                &self.id,
                &self.provider,
                provider,
            ));
        }
        Ok(())
    }
}

/// Limits measured in UTF-16 code units, except for the number of candidates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCandidateLimits {
    /// Maximum identifier length.
    pub id_chars: u64,
    /// Maximum display name length.
    pub name_chars: u64,
    /// Maximum description length.
    pub description_chars: u64,
    /// Maximum length of an optional usage hint.
    pub when_to_use_chars: u64,
    /// Maximum length of an instruction body.
    pub instructions_chars: u64,
    /// Maximum source label length.
    pub source_chars: u64,
    /// Maximum provider label length.
    pub provider_chars: u64,
    /// Maximum candidates from one provider.
    pub max_candidates: u64,
}

/// Bounds used to validate skill definitions and provider candidates.
pub const SKILL_CANDIDATE_LIMITS: SkillCandidateLimits = {
    use super::definition_constants::{
        MAX_SKILL_CANDIDATES, MAX_SKILL_DESCRIPTION_CHARS, MAX_SKILL_ID_CHARS, MAX_SKILL_INSTRUCTIONS_CHARS,
        MAX_SKILL_NAME_CHARS, MAX_SKILL_WHEN_TO_USE_CHARS,
    };
    SkillCandidateLimits {
        id_chars: MAX_SKILL_ID_CHARS,
        name_chars: MAX_SKILL_NAME_CHARS,
        description_chars: MAX_SKILL_DESCRIPTION_CHARS,
        when_to_use_chars: MAX_SKILL_WHEN_TO_USE_CHARS,
        instructions_chars: MAX_SKILL_INSTRUCTIONS_CHARS,
        source_chars: MAX_SKILL_NAME_CHARS,
        provider_chars: MAX_SKILL_NAME_CHARS,
        max_candidates: MAX_SKILL_CANDIDATES,
    }
};
