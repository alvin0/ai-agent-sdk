//! Catalog-level and per-provider limits. Admission order is observable when
//! two candidates claim an id or the second exceeds the serialized budget.
use super::{CatalogDecision, SkillCatalogAdmission};
use crate::skill::{SkillCandidateRejectionReason, definition_constants::MAX_SKILL_CANDIDATES};
use std::collections::HashMap;

/// Keep the end marker separate. The diagnostic names the first skipped record.
pub(crate) struct Scan {
    pub(crate) end: u64,
    pub(crate) truncated: bool,
}

impl Scan {
    pub(crate) fn new(count: u64) -> Self {
        Self {
            end: count.min(MAX_SKILL_CANDIDATES),
            truncated: count > MAX_SKILL_CANDIDATES,
        }
    }
}

impl CatalogDecision {
    pub(crate) fn rejection(self) -> SkillCandidateRejectionReason {
        match self {
            Self::Duplicate => SkillCandidateRejectionReason::DuplicateId,
            Self::CountLimit => SkillCandidateRejectionReason::CandidateLimit,
            Self::ByteLimit => SkillCandidateRejectionReason::CatalogByteLimit,
            Self::Accept | Self::Skip => SkillCandidateRejectionReason::CandidateInvalid,
        }
    }
}

impl SkillCatalogAdmission {
    pub(crate) fn legacy_scan(&self, count: u64) -> Result<Scan, f64> {
        if self.strict && u32::try_from(count).map_or(f64::INFINITY, f64::from) > self.max_skills {
            return Err(self.max_skills);
        }
        Ok(Scan::new(count))
    }

    pub(crate) fn limit_error(provider: &str, limit: f64) -> String {
        format!("skill provider '{provider}' exceeds the {limit}-candidate limit")
    }

    pub(crate) fn reject_message(provider: &str, reason: &str) -> String {
        format!("skill provider '{provider}' candidate was rejected: {reason}")
    }
}

/// A plugin charges the candidate and its reference before the common catalog
/// budget is applied. Its count check precedes the identity check.
pub(crate) struct SnapshotBudget {
    ids: HashMap<String, u64>,
    count: f64,
    bytes: f64,
    max_count: f64,
    max_bytes: f64,
}

impl SnapshotBudget {
    pub(crate) fn new(bytes: f64, max_count: f64, max_bytes: f64) -> Self {
        Self {
            ids: HashMap::new(),
            bytes,
            count: 0.0,
            max_count,
            max_bytes,
        }
    }

    pub(crate) fn inspect(&self, id: &str) -> Result<(), Option<u64>> {
        if self.count >= self.max_count {
            return Err(None);
        }
        if let Some(first) = self.ids.get(id) {
            return Err(Some(*first));
        }
        Ok(())
    }

    pub(crate) fn commit(&mut self, id: &str, slot: u64, size: f64) -> bool {
        let next = self.bytes + size + if self.count > 0.0 { 2.0 } else { 0.0 };
        if next > self.max_bytes {
            return false;
        }
        self.bytes = next;
        self.count += 1.0;
        self.ids.insert(id.to_owned(), slot);
        true
    }
}

pub(crate) struct Listing {
    pub(crate) key: u32,
    pub(crate) allowed: bool,
    pub(crate) candidate: bool,
}

impl SkillCatalogAdmission {
    /// Measuring the body may invoke application code. Defer it until after
    /// duplicate and limit checks when the entry came from a provider.
    pub(crate) fn assess<E>(
        &mut self,
        item: Listing,
        measure: impl FnOnce() -> Result<f64, E>,
    ) -> Result<CatalogDecision, E> {
        let result = self.preflight(item.key, item.allowed, item.candidate);
        if result != CatalogDecision::Accept {
            return Ok(result);
        }
        Ok(self.commit(item.key, measure()?, item.candidate))
    }
}

impl CatalogDecision {
    pub(crate) fn decline<E>(
        self,
        (candidate, strict): (bool, bool),
        diagnostic: impl FnOnce(SkillCandidateRejectionReason) -> Result<(), E>,
        failure: impl FnOnce(bool) -> Result<(), E>,
    ) -> Result<(), E> {
        if self == Self::Skip {
            return Ok(());
        }
        if candidate {
            diagnostic(self.rejection())?;
            if !strict {
                return Ok(());
            }
        }
        failure(self == Self::Duplicate)
    }
}

pub(crate) enum SnapshotError {
    Duplicate(u64),
    Invalid,
}

impl SnapshotBudget {
    pub(crate) fn excess(first: Option<u64>, strict: bool) -> (SkillCandidateRejectionReason, Option<SnapshotError>) {
        match first {
            Some(slot) => (
                SkillCandidateRejectionReason::DuplicateId,
                strict.then_some(SnapshotError::Duplicate(slot)),
            ),
            None => (
                SkillCandidateRejectionReason::CandidateLimit,
                strict.then_some(SnapshotError::Invalid),
            ),
        }
    }
}
