use super::super::sdk::SkillError;
use std::fmt;

/// Failure of a catalog operation. Application provider errors remain available as [SkillError].
#[derive(Debug)]
#[non_exhaustive]
pub enum SkillCatalogError {
    /// Configuration, definition or application error.
    Skill(SkillError),
    /// A provider's definition did not satisfy the catalog contract.
    InvalidProvider,
    /// A versioned snapshot failed validation.
    InvalidSnapshot,
    /// Two entries claimed the same name. Positions are zero-based.
    Conflict(SkillIdentityConflict),
    /// Malformed persisted skill reference.
    InvalidReference,
    /// No current provider owns the saved reference.
    MissingProvider,
    /// The definition, identity or resource root changed.
    UnavailableReference,
    /// The lookup was canceled, with the original reason.
    Cancelled(String),
}

/// Positions of a duplicate capability in the application or provider list.
#[derive(Debug)]
pub struct SkillIdentityConflict {
    /// Namespace in which the claim was made.
    pub namespace: &'static str,
    /// Position of the existing entry.
    pub first: u32,
    /// Position of the rejected entry.
    pub second: u32,
}

use crate::agent_definition::capabilities::Scope;

impl SkillIdentityConflict {
    pub(crate) fn provider(first: u32, second: u32) -> Self {
        Self {
            namespace: Scope::Provider.name(),
            first,
            second,
        }
    }
    pub(crate) fn skill(first: u32, second: u32) -> Self {
        Self {
            namespace: Scope::Skill.name(),
            first,
            second,
        }
    }
    /// Error code for the conflicting namespace.
    pub fn code(&self) -> &'static str {
        if self.namespace == Scope::Provider.name() {
            Scope::Provider.code()
        } else {
            Scope::Skill.code()
        }
    }
}

impl SkillCatalogError {
    /// Stable SDK error code where the operation defines one.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Skill(_) => None,
            Self::InvalidProvider => Some("SKILL_PROVIDER_INVALID"),
            Self::InvalidSnapshot => Some("SKILL_CATALOG_INVALID"),
            Self::Conflict(info) => Some(info.code()),
            Self::InvalidReference | Self::MissingProvider => Some("SKILL_REFERENCE_INVALID"),
            Self::UnavailableReference => Some("SKILL_REFERENCE_UNAVAILABLE"),
            Self::Cancelled(_) => Some("RUNTIME_OPERATION_ABORTED"),
        }
    }
}

impl fmt::Display for SkillCatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Skill(error) => &error.0,
            Self::InvalidProvider => "Skill provider definition is invalid",
            Self::InvalidSnapshot => "Skill catalog snapshot is invalid",
            Self::Conflict(_) => crate::composition::tool_source::CONFLICT,
            Self::MissingProvider => "Persisted skill reference has no matching provider",
            Self::InvalidReference => "Persisted skill reference is invalid",
            Self::UnavailableReference => "Persisted skill reference is unavailable",
            Self::Cancelled(reason) => reason,
        })
    }
}

impl std::error::Error for SkillCatalogError {}
impl From<SkillError> for SkillCatalogError {
    fn from(error: SkillError) -> Self {
        Self::Skill(error)
    }
}
impl From<serde_json::Error> for SkillCatalogError {
    fn from(error: serde_json::Error) -> Self {
        Self::Skill(error.into())
    }
}
pub(super) type ResultOf<T> = Result<T, SkillCatalogError>;
