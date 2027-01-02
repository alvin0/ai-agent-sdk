use super::super::{
    SkillCandidateRejectionReason,
    definition_constants::{MAX_SKILL_DIAGNOSTIC_ID_CHARS, SKILL_CANDIDATE_DIAGNOSTIC_CODE},
    provider_constants::SKILL_PROVIDER_LIMITS,
    provider_snapshot::{valid_label, valid_revision},
    sdk::validate_skill_id,
};
use super::{
    SkillCatalogError,
    errors::ResultOf,
    types::{ActivatedSkillSnapshot, SkillCandidate, SkillCatalogDiagnostic, SkillReference},
};
use serde_json::Value;

pub(crate) fn identifier(units: impl Iterator<Item = u16>) -> Vec<u16> {
    let max = usize::try_from(MAX_SKILL_DIAGNOSTIC_ID_CHARS).unwrap_or(usize::MAX);
    units.filter(|c| *c > 31 && *c != 127).take(max).collect()
}

pub(crate) const EVENT: &str = "skill-candidate-rejected";
pub(crate) const FALLBACK: &str = "unknown";

/// An absent or empty diagnostic identifier never exposes the unbounded source.
pub(crate) fn diagnostic_provider<T>(id: Option<T>, fallback: impl FnOnce(&'static str) -> T) -> T {
    id.unwrap_or_else(|| fallback(FALLBACK))
}

impl SkillCatalogDiagnostic {
    pub(super) fn new(provider: &str, id: &str, reason: SkillCandidateRejectionReason) -> Self {
        let bound = |text: &str| {
            let units = identifier(text.encode_utf16());
            (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
        };
        Self {
            kind: EVENT,
            code: SKILL_CANDIDATE_DIAGNOSTIC_CODE,
            provider_id: diagnostic_provider(bound(provider), String::from),
            candidate_id: bound(id),
            reason,
        }
    }
}

fn locator(value: &Option<Value>) -> bool {
    let Some(value) = value else { return true };
    let [
        _,
        _,
        _,
        (_, bytes),
        (_, fields),
        (_, items),
        (_, depth),
        (_, nodes),
        (_, key_bytes),
    ] = SKILL_PROVIDER_LIMITS;
    let size = |n| usize::try_from(n).unwrap_or(usize::MAX);
    crate::provider_http::policy::objects::Limits {
        max_object_fields: size(fields),
        max_array_items: size(items),
        max_depth: size(depth),
        max_nodes: size(nodes),
        max_key_bytes: size(key_bytes),
        max_bytes: size(bytes),
    }
    .accepts(value)
}

impl SkillCandidate {
    pub(super) fn reference(&self, revision: &str) -> SkillReference {
        SkillReference {
            id: self.summary.id.clone(),
            source: self.summary.source.clone(),
            provider: self.summary.provider.clone(),
            catalog_revision: revision.into(),
            locator: self.locator.clone(),
        }
    }

    pub(super) fn validate_plugin(&self, provider: &str) -> Result<(), SkillCandidateRejectionReason> {
        let row = &self.summary;
        if row.resource_base.is_some() || self.metadata.is_some() || self.path.is_some() {
            return Err(SkillCandidateRejectionReason::CandidateInvalid);
        }
        super::super::provider_snapshot::validate_summary(row, provider)?;
        if !locator(&self.locator) {
            return Err(SkillCandidateRejectionReason::LocatorInvalid);
        }
        Ok(())
    }
}

impl ActivatedSkillSnapshot {
    pub(super) fn validate(&self) -> ResultOf<()> {
        let row = &self.reference;
        if validate_skill_id(&row.id).is_err()
            || validate_skill_id(&row.provider).is_err()
            || !valid_label(&row.source, 256, false)
            || !valid_revision(&row.catalog_revision)
            || !locator(&row.locator)
            || self
                .resource_base
                .as_ref()
                .is_some_and(|base| !valid_label(base.value(), 65536, false))
        {
            return Err(SkillCatalogError::InvalidReference);
        }
        Ok(())
    }
}
