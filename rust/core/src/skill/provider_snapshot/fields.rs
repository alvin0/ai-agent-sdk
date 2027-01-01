use super::super::{SkillCandidateRejectionReason, sdk::SkillSummary};
use super::{identity, valid_label};
use serde_json::Value;

#[derive(Clone, Copy)]
pub(super) enum Field {
    Id,
    Provider,
    Name,
    Description,
    Hint,
    Source,
}

impl Field {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Provider => "provider",
            Self::Name => "name",
            Self::Description => "description",
            Self::Hint => "whenToUse",
            Self::Source => "source",
        }
    }
    pub(super) fn rejection(self) -> SkillCandidateRejectionReason {
        match self {
            Self::Id => SkillCandidateRejectionReason::IdInvalid,
            Self::Provider => SkillCandidateRejectionReason::ProviderMismatch,
            Self::Name => SkillCandidateRejectionReason::NameInvalid,
            Self::Description => SkillCandidateRejectionReason::DescriptionInvalid,
            Self::Hint => SkillCandidateRejectionReason::TriggerInvalid,
            Self::Source => SkillCandidateRejectionReason::CandidateInvalid,
        }
    }
    pub(super) fn optional(self) -> bool {
        matches!(self, Self::Hint)
    }

    pub(super) fn validate(self, text: Option<&str>, owner: &str) -> Result<(), SkillCandidateRejectionReason> {
        let Some(text) = text else {
            return if self.optional() { Ok(()) } else { Err(self.rejection()) };
        };
        let bytes = match self {
            Self::Description | Self::Hint => 2048,
            _ => 256,
        };
        let valid = valid_label(text, bytes, false)
            && match self {
                Self::Provider => text == owner,
                Self::Id => identity(&Value::String(text.to_owned())),
                _ => true,
            };
        if valid { Ok(()) } else { Err(self.rejection()) }
    }
}

pub(in crate::skill) fn validate_summary(
    row: &SkillSummary,
    provider: &str,
) -> Result<(), SkillCandidateRejectionReason> {
    Field::Id.validate(Some(&row.id), provider)?;
    Field::Provider.validate(Some(&row.provider), provider)?;
    Field::Name.validate(Some(&row.name), provider)?;
    Field::Description.validate(Some(&row.description), provider)?;
    Field::Hint.validate(row.when_to_use.as_deref(), provider)?;
    Field::Source.validate(Some(&row.source), provider)
}
