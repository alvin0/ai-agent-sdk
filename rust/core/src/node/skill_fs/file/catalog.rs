//! The filesystem plugin retains responsibility for interpreting file locators.
use super::{FileCandidate, FileCatalog, FileReference, Files};
use crate::skill::{
    provider::{SkillCandidate, SkillCatalogSnapshot, SkillReference},
    sdk::SkillError,
};
use serde::Deserialize;

impl Files {
    /// Narrow the configured scope for one lookup. Explicit project roots take precedence.
    pub fn for_lookup(mut self, cwd: Option<String>, allowed: Option<Vec<String>>) -> Self {
        if let Some(cwd) = cwd
            && self.cwd.is_empty()
        {
            self.cwd = cwd
        }
        if let Some(mut ids) = allowed {
            if let Some(config) = &self.allowed {
                ids.retain(|id| config.contains(id));
            }
            self.allowed = Some(ids);
        }
        self
    }
}

impl TryFrom<SkillReference> for FileReference {
    type Error = serde_json::Error;

    fn try_from(reference: SkillReference) -> Result<Self, Self::Error> {
        Ok(Self {
            id: reference.id,
            source: reference.source,
            provider: reference.provider,
            locator: serde_json::from_value(reference.locator.unwrap_or_default())?,
        })
    }
}

fn candidate(item: FileCandidate) -> Result<SkillCandidate, SkillError> {
    let row = FileCatalog::row(&item);
    Ok(SkillCandidate {
        summary: crate::skill::sdk::SkillSummary::deserialize(&row)?,
        locator: row.get("locator").cloned(),
        path: None,
        metadata: None,
    })
}

impl TryFrom<FileCatalog> for SkillCatalogSnapshot {
    type Error = SkillError;
    fn try_from(list: FileCatalog) -> Result<Self, Self::Error> {
        let candidates = list.candidates.into_iter().map(candidate).collect::<Result<_, _>>()?;
        Ok(Self {
            revision: list.revision,
            candidates,
        })
    }
}
