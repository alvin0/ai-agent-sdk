//! Filesystem skill plans over the discovery, activation and resource reader effects.
use super::{config, run};
use crate::{
    io::{AbortController, Host},
    node::field,
    skill::sdk::{Skill, SkillError, SkillSummary},
};
use serde_json::{Value, json};
use std::sync::Arc;

/// A filesystem candidate with an opaque origin and revision. Only its provider may open it.
#[derive(Clone)]
pub struct FileCandidate {
    summary: SkillSummary,
    location: Value,
    owner: Arc<()>,
}
impl std::ops::Deref for FileCandidate {
    type Target = SkillSummary;
    fn deref(&self) -> &SkillSummary {
        &self.summary
    }
}

/// An ordered set of explicit skill roots. Implicit home discovery is disabled.
#[derive(Clone)]
pub struct Files {
    owner: Arc<()>,
    roots: Vec<Value>,
    /// Optional list of permitted ids. An empty list blocks all candidates.
    pub allowed: Option<Vec<String>>,
    /// Maximum results. None selects 1024.
    pub max_candidates: Option<u32>,
    /// Maximum root entries per scan. None selects 4096.
    pub max_root_entries: Option<u32>,
}
impl Files {
    /// Create a provider with one explicit root and source label.
    pub fn new(root: String, source: String) -> Self {
        let mut files = Self {
            owner: Arc::new(()),
            roots: Vec::new(),
            allowed: None,
            max_candidates: None,
            max_root_entries: None,
        };
        files.append(root, source);
        files
    }

    /// Append a lower-priority root for discovery.
    pub fn append(&mut self, root: String, source: String) {
        self.roots.push(json!({"path":root,"source":source}));
    }

    /// Discover validated candidates without fetching their resource contents.
    pub async fn list(&self, host: &impl Host) -> Result<Vec<FileCandidate>, SkillError> {
        let config = config(&json!({"maxCandidates":self.max_candidates,"maxRootEntries":self.max_root_entries}))
            .map_err(SkillError::fault)?;
        let input = json!({"config":config,"options":{"roots":self.roots},"allowed":self.allowed});
        let result = run(host, "list", &input, &AbortController::new().signal())
            .await
            .map_err(SkillError::fault)?;
        let rows: Vec<Value> = serde_json::from_value(result)?;
        rows.into_iter()
            .map(|location| {
                let summary: SkillSummary = serde_json::from_value(location.clone())?;
                summary.validate()?;
                Ok(FileCandidate {
                    summary,
                    location,
                    owner: self.owner.clone(),
                })
            })
            .collect()
    }

    fn check(&self, item: &FileCandidate) -> Result<(), SkillError> {
        if !Arc::ptr_eq(&item.owner, &self.owner) {
            return Err(SkillError("Candidate belongs to another skill provider".into()));
        }
        Ok(())
    }

    /// Read instructions and a manifest without opening the resources themselves.
    pub async fn load(&self, host: &impl Host, item: &FileCandidate) -> Result<Option<Skill>, SkillError> {
        self.check(item)?;
        let result = run(host, "load", &item.location, &AbortController::new().signal())
            .await
            .map_err(SkillError::fault)?;
        if result.is_null() {
            return Ok(None);
        }
        let skill = Skill::loaded(&result)?;
        if skill.summary.id != item.id {
            return Err(SkillError("Skill identity changed after discovery".into()));
        }
        Ok(Some(skill))
    }

    /// Resolve and bound a single relative resource under the discovered directory.
    pub async fn read_resource(
        &self,
        host: &impl Host,
        item: &FileCandidate,
        path: &str,
    ) -> Result<Option<String>, SkillError> {
        self.check(item)?;
        let input = json!({"id":item.id,"resource":path,"locator":field(&item.location,"locator")});
        let result = run(host, "resource", &input, &AbortController::new().signal())
            .await
            .map_err(SkillError::fault)?;
        Ok(result.as_str().map(str::to_owned))
    }
}
