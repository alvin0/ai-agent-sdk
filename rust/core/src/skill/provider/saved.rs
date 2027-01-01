//! Snapshots contain names and versioned references, never loaded text or resource bodies.
use super::{ActivatedSkillSnapshot, RuntimeSkillCatalog, SkillCatalogError, SkillError, errors::ResultOf};
use crate::skill::{
    prepare::{Legacy, Port},
    sdk::SkillResourceBase,
};
use serde::{Deserialize, Serialize};

/// One activated definition. A plugin keeps its exact revision and locator.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedSkill {
    /// Versioned activation.
    Reference(ActivatedSkillSnapshot),
    /// Direct or candidate-based activation.
    Named(NamedSkill),
}

/// The discovery identity of a non-versioned skill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NamedSkill {
    /// Skill id.
    pub id: String,
    /// Provider identifier, inline for a local definition.
    pub provider: String,
    /// Logical origin.
    pub source: String,
    /// Expected resource location. No location by default.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub resource_base: Option<SkillResourceBase>,
}

/// Pending or current activations of a session. Empty by default.
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedSkills {
    /// Restore in this order before sending the first request.
    pub activated: Vec<SavedSkill>,
}

impl RuntimeSkillCatalog {
    pub(crate) fn save(&self) -> SavedSkills {
        let current = self.current();
        let activated = current
            .active
            .iter()
            .filter_map(|(id, activation)| {
                if let Some(saved) = &activation.saved {
                    return Some(SavedSkill::Reference(saved.clone()));
                }
                let row = &current.entries.get(id)?.summary;
                Some(SavedSkill::Named(NamedSkill {
                    id: id.clone(),
                    source: row.source.clone(),
                    provider: row.provider.clone(),
                    resource_base: row.resource_base.clone(),
                }))
            })
            .collect();
        SavedSkills { activated }
    }
}

pub(crate) struct Restore<'a> {
    pub(crate) agent: &'a str,
    pub(crate) catalog: Option<&'a RuntimeSkillCatalog>,
    pub(crate) pending: &'a [SavedSkill],
}

impl Restore<'_> {
    fn entry(&self, index: u64) -> ResultOf<&SavedSkill> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.pending.get(i))
            .ok_or(SkillCatalogError::InvalidReference)
    }
    fn named(&self, index: u64) -> ResultOf<&NamedSkill> {
        match self.entry(index)? {
            SavedSkill::Named(name) => Ok(name),
            _ => Err(SkillCatalogError::InvalidReference),
        }
    }
    fn plugin(&self, index: u64) -> ResultOf<&ActivatedSkillSnapshot> {
        match self.entry(index)? {
            SavedSkill::Reference(saved) => Ok(saved),
            _ => Err(SkillCatalogError::InvalidReference),
        }
    }
    fn runtime(&self) -> ResultOf<&RuntimeSkillCatalog> {
        self.catalog.ok_or(SkillCatalogError::MissingProvider)
    }
}

impl Port for Restore<'_> {
    type Error = SkillCatalogError;
    fn count(&self) -> u64 {
        u64::try_from(self.pending.len()).unwrap_or(u64::MAX)
    }
    async fn catalog(&self) -> ResultOf<bool> {
        Ok(self.catalog.is_some())
    }
    async fn agent(&self) -> ResultOf<String> {
        Ok(self.agent.to_owned())
    }
    async fn reference(&self, index: u64) -> ResultOf<bool> {
        Ok(matches!(self.entry(index)?, SavedSkill::Reference(_)))
    }
    async fn validate(&self, index: u64) -> ResultOf<()> {
        self.runtime()?.owner(self.plugin(index)?).map(drop)
    }
    async fn discover(&self) -> ResultOf<()> {
        self.runtime()?.discover().await.map(drop)
    }
    async fn restore(&self, index: u64) -> ResultOf<()> {
        self.runtime()?.restore_reference(self.plugin(index)?).await.map(drop)
    }
    async fn facts(&self, index: u64) -> ResultOf<Legacy> {
        let saved = self.named(index)?;
        let state = self.runtime()?.current();
        let row = state.entries.get(&saved.id).map(|entry| &entry.summary);
        Ok(Legacy {
            id: saved.id.clone(),
            available: row.is_some(),
            owner: row.is_some_and(|row| row.provider == saved.provider && row.source == saved.source),
            resource: row.is_some_and(|row| row.resource_base == saved.resource_base),
        })
    }
    async fn activate(&self, index: u64) -> ResultOf<bool> {
        Ok(self.runtime()?.activate(&self.named(index)?.id).await?.is_some())
    }
    async fn clear(&self) -> ResultOf<()> {
        Ok(())
    }
    async fn reject(&self, message: String) -> ResultOf<()> {
        Err(SkillError(message).into())
    }
}
