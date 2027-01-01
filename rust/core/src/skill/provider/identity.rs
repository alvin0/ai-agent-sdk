//! Stable source positions for definition and catalog diagnostics.
use super::SkillIdentityConflict;
use std::collections::HashMap;

pub(crate) const PROVIDER_KIND: &str = "skill-provider";

/// Definition lists count providers only. Catalogs count inline sources as well.
#[derive(Default)]
pub(crate) struct Providers {
    seen: HashMap<String, u32>,
}

impl Providers {
    pub(crate) fn index(&self, slot: usize, filtered: bool) -> Option<u32> {
        u32::try_from(if filtered { self.seen.len() } else { slot }).ok()
    }

    pub(crate) fn check(&self, id: &str, position: u32) -> Result<(), SkillIdentityConflict> {
        if let Some(first) = self.seen.get(id) {
            return Err(SkillIdentityConflict::provider(*first, position));
        }
        Ok(())
    }

    pub(crate) fn claim(&mut self, id: String, position: u32) {
        self.seen.insert(id, position);
    }

    pub(super) fn register(&mut self, id: &str, index: usize) -> Result<(), super::SkillCatalogError> {
        use super::super::{sdk::SkillError, validation};
        let position = self
            .index(index, false)
            .ok_or(super::SkillCatalogError::InvalidProvider)?;
        validation::dispatch("identity", &serde_json::json!({"id":id,"label":"skill provider"}))
            .map_err(SkillError::fault)?;
        self.check(id, position).map_err(super::SkillCatalogError::Conflict)?;
        self.claim(id.to_owned(), position);
        Ok(())
    }
}
