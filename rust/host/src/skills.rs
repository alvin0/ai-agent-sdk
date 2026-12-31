//! Ordered skill catalogs and bounded filesystem discovery.
pub use crate::core::{
    node::skill_fs::file::{FileCandidate, FileReference},
    skill::sdk::{Invocation, ResourceSummary, Skill, SkillCatalog, SkillError, SkillSummary},
};
use crate::{TokioHost, core::node::skill_fs::file::Files};
use std::path::PathBuf;

/// Read SKILL.md bundles under explicit roots. Each call owns and closes its file handles.
#[derive(Clone)]
pub struct FileSystemSkills {
    files: Files,
}

fn checked_path(path: impl Into<PathBuf>) -> Result<String, SkillError> {
    path.into()
        .into_os_string()
        .into_string()
        .map_err(|_| SkillError("Skill path must be UTF-8".into()))
}

impl FileSystemSkills {
    /// Discover under a UTF-8 root. Defaults to 1024 candidates and 4096 entries per root.
    pub fn new(path: impl Into<PathBuf>, source: impl Into<String>) -> Result<Self, SkillError> {
        Ok(Self {
            files: Files::new(checked_path(path)?, source.into()),
        })
    }

    /// Append a lower-priority UTF-8 directory. The first match for a skill id wins.
    pub fn root(mut self, path: impl Into<PathBuf>, source: impl Into<String>) -> Result<Self, SkillError> {
        self.files.append(checked_path(path)?, source.into());
        Ok(self)
    }

    /// Restrict discovery to a list of ids. An empty list disables discovery.
    pub fn allowed(mut self, ids: Vec<String>) -> Self {
        self.files.allowed = Some(ids);
        self
    }

    /// Override the candidate and root scan limits.
    pub fn limits(mut self, candidates: u32, entries: u32) -> Self {
        self.files.max_candidates = Some(candidates);
        self.files.max_root_entries = Some(entries);
        self
    }

    /// Return metadata with opaque locations for subsequent use.
    pub async fn list(&self) -> Result<Vec<FileCandidate>, SkillError> {
        self.perform(async |files, host| files.list(&host).await).await
    }

    /// Resolve a saved identity under these roots and restrictions.
    /// A missing, moved, modified or disallowed skill returns `None`.
    pub async fn resolve(&self, reference: &FileReference) -> Result<Option<FileCandidate>, SkillError> {
        let reference = reference.clone();
        self.perform(async move |files, host| files.resolve(&host, &reference).await)
            .await
    }

    /// Read a skill and its resource manifest.
    pub async fn load(&self, item: &FileCandidate) -> Result<Option<Skill>, SkillError> {
        let item = item.clone();
        self.perform(async move |files, host| files.load(&host, &item).await)
            .await
    }

    /// Read a bounded text resource by normalized relative path.
    pub async fn read_resource(&self, item: &FileCandidate, path: &str) -> Result<Option<String>, SkillError> {
        let item = item.clone();
        let path = path.to_owned();
        self.perform(async move |files, host| files.read_resource(&host, &item, &path).await)
            .await
    }

    async fn perform<T: Send + 'static>(
        &self,
        run: impl AsyncFnOnce(Files, TokioHost) -> Result<T, SkillError> + Send + 'static,
    ) -> Result<T, SkillError> {
        let files = self.files.clone();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let host = TokioHost::new().map_err(|e| SkillError(e.to_string()))?;
            runtime.block_on(run(files, host))
        })
        .await
        .map_err(|_| SkillError("Skill file worker stopped".into()))?
    }
}
