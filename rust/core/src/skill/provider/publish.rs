use super::super::{
    SkillCandidateRejectionReason, discovery, provider_snapshot,
    sdk::{Skill, SkillError, SkillSummary},
};
use super::{
    Entries, Entry, Handle, RuntimeSkillCatalog, SkillCatalogBuilder, SkillCatalogError, SkillIdentityConflict, Source,
    errors::ResultOf, types::*,
};
use crate::skills::{
    CatalogDecision, SkillCatalogAdmission,
    admission::{Listing, Scan, SnapshotBudget, SnapshotError},
};
use serde_json::json;
use std::{collections::HashMap, sync::Arc};

pub(super) struct Refresh<'a> {
    config: &'a SkillCatalogBuilder,
    entries: Entries,
    admission: SkillCatalogAdmission,
    ids: HashMap<String, u32>,
}

impl RuntimeSkillCatalog {
    /// Refresh the list in provider order. A canceled waiter never detaches a running refresh.
    pub async fn discover(&self) -> ResultOf<Vec<SkillSummary>> {
        self.cancelable(self.refresh()).await
    }

    async fn collect_sources(&self, next: &mut Refresh<'_>) -> ResultOf<()> {
        let config = &self.inner.config;
        for (index, source) in config.sources.iter().enumerate() {
            let options = SkillProviderListOptions {
                lookup: self.options.clone(),
                allowed_skill_ids: config.allowed.clone(),
            };
            match source {
                Source::Inline(skill) => next.inline(index, skill)?,
                Source::Provider(port) => {
                    let items = port.effects.list(options).await?;
                    self.check_signal()?;
                    next.legacy(index, &port.id, items)?;
                }
                Source::Plugin(port) => {
                    let list = port.effects.list(options).await?;
                    self.check_signal()?;
                    next.snapshot(index, &port.id, list)?;
                }
            }
        }
        Ok(())
    }

    async fn refresh(&self) -> ResultOf<Vec<SkillSummary>> {
        let _ticket = self.inner.calls.acquire().await;
        let config = &self.inner.config;
        let mut next = Refresh::new(config);
        if !discovery::disabled(config.allowed.as_ref().map(Vec::len)) {
            self.collect_sources(&mut next).await?;
        }
        self.check_signal()?;
        let missing = config
            .allowed
            .iter()
            .flatten()
            .filter(|id| !next.entries.contains_key(*id))
            .map(String::as_str)
            .collect::<Vec<_>>();
        discovery::required(missing).map_err(SkillError)?;
        let mut state = self.current();
        let before = std::mem::replace(&mut state.entries, next.entries);
        let super::Catalog {
            active,
            entries,
            discovered,
        } = &mut *state;
        active.retain(|id, _| super::revision::same(before.get(id), entries.get(id)));
        *discovered = true;
        Ok(entries.values().map(|entry| entry.summary.clone()).collect())
    }
}

impl<'a> Refresh<'a> {
    fn new(config: &'a SkillCatalogBuilder) -> Self {
        Self {
            config,
            entries: Entries::new(),
            ids: HashMap::new(),
            admission: SkillCatalogAdmission::new(f64::from(config.maximum), f64::from(config.bytes), config.strict),
        }
    }

    pub(super) fn direct(config: &SkillCatalogBuilder) -> ResultOf<Entries> {
        let mut next = Refresh::new(config);
        for (index, source) in config.sources.iter().enumerate() {
            if let Source::Inline(skill) = source {
                next.inline(index, skill)?;
            }
        }
        Ok(next.entries)
    }

    fn inline(&mut self, source: usize, skill: &Arc<Skill>) -> ResultOf<()> {
        let entry = Entry {
            summary: skill.summary.clone(),
            source,
            handle: Handle::Direct(skill.clone()),
        };
        self.add(entry, || skill.size())
    }

    fn observe(&self, provider: &str, id: &str, reason: SkillCandidateRejectionReason) {
        if let Some(observer) = &self.config.observer {
            observer(SkillCatalogDiagnostic::new(provider, id, reason));
        }
    }

    fn truncated(&self, provider: &str, id: &str) -> ResultOf<()> {
        self.observe(provider, id, SkillCandidateRejectionReason::CandidateLimit);
        if self.config.strict {
            return Err(SkillError(SkillCatalogAdmission::reject_message(provider, "candidate-limit")).into());
        }
        Ok(())
    }

    fn invalid(&self, provider: &str, id: &str, error: crate::skill::SkillCandidateValidationError) -> ResultOf<()> {
        if self.config.strict {
            return Err(SkillError(error.to_string()).into());
        }
        self.observe(provider, id, error.reason);
        Ok(())
    }

    fn legacy(&mut self, source: usize, provider: &str, items: Vec<SkillCandidate>) -> ResultOf<()> {
        let count = u64::try_from(items.len()).unwrap_or(u64::MAX);
        let scan = self
            .admission
            .legacy_scan(count)
            .map_err(|limit| SkillError(SkillCatalogAdmission::limit_error(provider, limit)))?;
        for (index, item) in items.into_iter().enumerate() {
            let id = &item.summary.id;
            if u64::try_from(index).unwrap_or(u64::MAX) >= scan.end {
                self.truncated(provider, id)?;
                break;
            }
            if let Err(error) = item.summary.validate_candidate_for(provider) {
                self.invalid(provider, id, error)?;
                continue;
            }
            let entry = Entry {
                source,
                summary: item.summary.clone(),
                handle: Handle::Candidate(item.clone()),
            };
            self.add(entry, || size(&item))?;
        }
        Ok(())
    }

    fn add(&mut self, entry: Entry, size: impl FnOnce() -> Result<f64, SkillError>) -> ResultOf<()> {
        let id = &entry.summary.id;
        let allowed = self.config.allowed.as_ref().is_none_or(|ids| ids.contains(id));
        let next = u32::try_from(self.entries.len()).map_err(|_| SkillCatalogError::InvalidSnapshot)?;
        let key = self.ids.get(id).copied().unwrap_or(next);
        let candidate = !matches!(&entry.handle, Handle::Direct(_));
        let status = self.admission.assess(
            Listing {
                key,
                allowed,
                candidate,
            },
            size,
        )?;
        if status == CatalogDecision::Accept {
            self.ids.insert(id.clone(), key);
            self.entries.insert(id.clone(), Arc::new(entry));
            return Ok(());
        }
        status.decline(
            (candidate, self.config.strict),
            |reason| {
                self.observe(&entry.summary.provider, id, reason);
                Ok(())
            },
            |duplicate| {
                if duplicate {
                    return Err(SkillCatalogError::Conflict(SkillIdentityConflict::skill(key, next)));
                }
                Err(SkillError(self.admission.limit_message(status)).into())
            },
        )
    }

    fn snapshot(&mut self, source: usize, provider: &str, list: SkillCatalogSnapshot) -> ResultOf<()> {
        let revision = &list.revision;
        if !provider_snapshot::valid_revision(revision) {
            return Err(SkillCatalogError::InvalidSnapshot);
        }
        let count = u64::try_from(list.candidates.len()).unwrap_or(u64::MAX);
        let scan = Scan::new(count);
        let bytes = size(&json!({"revision":revision,"candidates":[],"references":[]}))?;
        let mut budget = SnapshotBudget::new(bytes, f64::from(self.config.maximum), f64::from(self.config.bytes));
        for (index, item) in list.candidates.into_iter().enumerate() {
            let slot = u64::try_from(index).unwrap_or(u64::MAX);
            let id = &item.summary.id;
            if slot >= scan.end {
                self.rejected(provider, id, SkillCandidateRejectionReason::CandidateLimit)?;
                break;
            }
            if let Err(reason) = item.validate_plugin(provider) {
                self.rejected(provider, id, reason)?;
                continue;
            }
            if let Err(first) = budget.inspect(id) {
                self.excess(provider, id, (first, slot))?;
                continue;
            }
            let reference = item.reference(revision);
            let measured = size(&item)?;
            if !budget.commit(id, slot, measured + size(&reference)?) {
                self.rejected(provider, id, SkillCandidateRejectionReason::CatalogByteLimit)?;
                continue;
            }
            let entry = Entry {
                source,
                summary: item.summary,
                handle: Handle::Reference(reference),
            };
            self.add(entry, || Ok(measured))?;
        }
        Ok(())
    }

    fn rejected(&self, provider: &str, id: &str, reason: SkillCandidateRejectionReason) -> ResultOf<()> {
        self.observe(provider, id, reason);
        if self.config.strict {
            return Err(SkillCatalogError::InvalidSnapshot);
        }
        Ok(())
    }

    fn excess(&self, provider: &str, id: &str, (first, slot): (Option<u64>, u64)) -> ResultOf<()> {
        let (reason, error) = SnapshotBudget::excess(first, self.config.strict);
        self.observe(provider, id, reason);
        let position = |n| u32::try_from(n).unwrap_or(u32::MAX);
        match error {
            Some(SnapshotError::Invalid) => Err(SkillCatalogError::InvalidSnapshot),
            Some(SnapshotError::Duplicate(previous)) => Err(SkillCatalogError::Conflict(SkillIdentityConflict::skill(
                position(previous),
                position(slot),
            ))),
            None => Ok(()),
        }
    }
}

fn size(value: &impl serde::Serialize) -> Result<f64, SkillError> {
    let mut encoded = String::new();
    crate::js_json::write_value(&serde_json::to_value(value)?, &mut encoded, crate::js_json::js_number);
    Ok(u32::try_from(encoded.len()).map_or(f64::INFINITY, f64::from))
}
