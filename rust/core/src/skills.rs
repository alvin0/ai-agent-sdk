//! Ordered admission for one skill catalog discovery.

pub(crate) mod admission;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum CatalogDecision {
    Accept = 0,
    Skip = 1,
    Duplicate = 2,
    CountLimit = 3,
    ByteLimit = 4,
}

/// Admission state for a single catalog refresh. The host interns identities
/// and retains candidates, summaries, and diagnostic effects.
pub struct SkillCatalogAdmission {
    identities: HashSet<u32>,
    count: f64,
    bytes: f64,
    max_skills: f64,
    max_bytes: f64,
    strict: bool,
}

impl SkillCatalogAdmission {
    #[must_use]
    pub fn new(max_skills: f64, max_bytes: f64, strict: bool) -> Self {
        Self {
            identities: HashSet::new(),
            count: 0.0,
            bytes: 0.0,
            max_skills,
            max_bytes,
            strict,
        }
    }

    /// Provider candidates check duplicate and count first, before the host
    /// serializes a potentially observable JavaScript value.
    #[must_use]
    pub fn preflight(&self, id: u32, allowed: bool, candidate: bool) -> CatalogDecision {
        if !allowed {
            return CatalogDecision::Skip;
        }
        if !candidate {
            return CatalogDecision::Accept;
        }
        if self.identities.contains(&id) {
            return CatalogDecision::Duplicate;
        }
        self.capacity()
    }

    /// Admit an already measured entry. Direct definitions check bytes first,
    /// then count, then identity.
    pub fn commit(&mut self, id: u32, bytes: f64, candidate: bool) -> CatalogDecision {
        if candidate {
            let decision = self.preflight(id, true, true);
            if decision != CatalogDecision::Accept {
                return decision;
            }
        }
        let total = self.bytes + bytes;
        if total > self.max_bytes {
            return CatalogDecision::ByteLimit;
        }
        self.bytes = total;
        let capacity = self.capacity();
        if capacity != CatalogDecision::Accept {
            return capacity;
        }
        if !self.identities.insert(id) {
            return CatalogDecision::Duplicate;
        }
        self.count += 1.0;
        CatalogDecision::Accept
    }

    pub(crate) fn limit_message(&self, decision: CatalogDecision) -> String {
        if decision == CatalogDecision::CountLimit {
            format!("skill catalog exceeds {} entries", self.max_skills)
        } else {
            format!("skill catalog exceeds {} serialized bytes", self.max_bytes)
        }
    }

    fn capacity(&self) -> CatalogDecision {
        if self.count >= self.max_skills {
            CatalogDecision::CountLimit
        } else {
            CatalogDecision::Accept
        }
    }

    #[must_use]
    pub fn strict(&self) -> bool {
        self.strict
    }
}

#[cfg(test)]
mod tests {
    use super::{CatalogDecision, SkillCatalogAdmission};

    #[test]
    fn checks_provider_duplicates_and_count_before_serialization() {
        use CatalogDecision::{Accept, CountLimit, Duplicate, Skip};
        let mut policy = SkillCatalogAdmission::new(1.0, 20.0, false);
        assert_eq!(policy.preflight(0, false, true), Skip);
        assert_eq!(policy.preflight(0, true, true), Accept);
        assert_eq!(policy.commit(0, 20.0, true), Accept);
        assert_eq!(policy.preflight(0, true, true), Duplicate);
        assert_eq!(policy.preflight(1, true, true), CountLimit);
        assert!(!policy.strict());
    }

    #[test]
    fn checks_direct_bytes_before_count_and_duplicate() {
        use CatalogDecision::{Accept, ByteLimit, CountLimit, Duplicate};
        let mut policy = SkillCatalogAdmission::new(1.0, 5.0, true);
        assert_eq!(policy.commit(0, 5.0, false), Accept);
        assert_eq!(policy.preflight(0, true, false), Accept);
        assert_eq!(policy.commit(0, 1.0, false), ByteLimit);
        assert_eq!(policy.commit(0, 0.0, false), CountLimit);
        let mut policy = SkillCatalogAdmission::new(2.0, 10.0, true);
        assert_eq!(policy.commit(0, 5.0, false), Accept);
        assert_eq!(policy.commit(0, 1.0, false), Duplicate);
        assert!(policy.strict());
    }
}
