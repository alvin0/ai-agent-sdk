//! Ordered skill catalogs and bounded filesystem discovery.
mod files;
pub use crate::core::{
    node::skill_fs::file::{
        FileCandidate, FileCatalog, FileReference, FileSystemSkillIoEvent, FileSystemSkillIoOperation,
        FileSystemSkillIoPhase,
    },
    skill::{
        AgentSkillOptions, SKILL_CANDIDATE_LIMITS, SkillCandidateLimits, SkillCandidateRejectionReason,
        SkillCandidateValidationError, SkillTool, SkillTools,
        definition_constants::*,
        provider::*,
        provider_constants::{SKILL_ERROR_CODES, SKILL_PROVIDER_API_VERSION},
        sdk::{
            Invocation, ResourceSummary, Skill, SkillCatalog, SkillError, SkillResourceBase, SkillSummary,
            validate_skill_id, validate_skill_resource_path,
        },
        tool_names::SKILL_TOOL_NAMES,
    },
};
use crate::{TokioHost, core::node::skill_fs::file::Files};
use std::{path::PathBuf, sync::Arc};

type Listener = Arc<dyn Fn(FileSystemSkillIoEvent) + Send + Sync>;

/// Read SKILL.md bundles. Defaults to project discovery without user roots or an observer.
#[derive(Clone, Default)]
pub struct FileSystemSkills {
    files: Files,
    listener: Option<Listener>,
    cancel: crate::Cancel,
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
            ..Self::default()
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
        let listener = self.listener.clone();
        let cancel = self.cancel.clone();
        let (_live, dropped) = tokio::sync::oneshot::channel::<()>();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let host = TokioHost::new().map_err(|e| SkillError(e.to_string()))?;
            runtime.block_on(async move {
                tokio::select! {
                    biased;
                    reason = cancel.cancelled() => Err(SkillError(reason.to_owned())),
                    _ = dropped => Err(SkillError("Skill lookup dropped".into())),
                    result = run(files, observing(host, listener)) => result,
                }
            })
        })
        .await
        .map_err(|_| SkillError("Skill file worker stopped".into()))?
    }
}

fn observing(host: TokioHost, listener: Option<Listener>) -> TokioHost {
    let Some(listener) = listener else { return host };
    host.with_callback("node.skill.io", async move |value, _| {
        if let Ok(event) = serde_json::from_value(value) {
            let _observed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener(event)));
        }
        Ok(serde_json::Value::Null)
    })
}

/// One directory containing skill bundles. The default source is custom-N in root order.
pub struct FileSystemSkillRoot {
    /// Directory to scan.
    pub path: PathBuf,
    /// Source recorded on every skill, derived from position when absent.
    pub source: Option<String>,
}

impl FileSystemSkillRoot {
    /// A directory with a positional source label.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            source: None,
        }
    }

    /// Override the default custom-N label.
    #[must_use]
    pub fn source(mut self, label: impl Into<String>) -> Self {
        self.source = Some(label.into());
        self
    }
}

impl FileSystemSkills {
    /// Discover from this directory up to the Git root. Only .agents/skills is enabled by default.
    pub fn project(cwd: impl Into<PathBuf>) -> Result<Self, SkillError> {
        Self::default().cwd(cwd)
    }

    /// Change the project search base. If omitted, discovery starts in the process working directory.
    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Result<Self, SkillError> {
        self.files.cwd = checked_path(cwd)?;
        Ok(self)
    }

    /// Replace all roots. Even an empty list disables project and home discovery.
    pub fn roots(mut self, roots: impl IntoIterator<Item = FileSystemSkillRoot>) -> Result<Self, SkillError> {
        self.files.clear_roots();
        for root in roots {
            self.files.add_root(checked_path(root.path)?, root.source);
        }
        Ok(self)
    }

    /// Name used in saved references. Defaults to filesystem.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.files.id = Some(id.into());
        self
    }

    /// Include project .agents/skills by default unless explicit roots are provided.
    #[must_use]
    pub fn include_project_agents(mut self, enabled: bool) -> Self {
        self.files.project_agents = Some(enabled);
        self
    }

    /// Include project .dsh/skills after project agent roots. Disabled by default.
    #[must_use]
    pub fn include_project_dsh(mut self, enabled: bool) -> Self {
        self.files.project_dsh = enabled;
        self
    }

    /// Include the user's .agents/skills last. Disabled by default.
    #[must_use]
    pub fn include_user_agents(mut self, enabled: bool) -> Self {
        self.files.user_agents = enabled;
        self
    }

    /// Maximum number of retained candidates. Defaults to 1024.
    #[must_use]
    pub fn max_candidates(mut self, limit: u32) -> Self {
        self.files.max_candidates = Some(limit);
        self
    }

    /// Per-directory entry budget. Defaults to 4096.
    #[must_use]
    pub fn max_root_entries(mut self, limit: u32) -> Self {
        self.files.max_root_entries = Some(limit);
        self
    }

    /// Observe reads and scans in order on the file worker. No observer is installed by default.
    #[must_use]
    pub fn on_io(mut self, observe: impl Fn(FileSystemSkillIoEvent) + Send + Sync + 'static) -> Self {
        self.listener = Some(Arc::new(observe));
        self
    }

    /// Bind operations to a cancellation signal. Independent by default.
    #[must_use]
    pub fn with_cancel(mut self, cancel: crate::Cancel) -> Self {
        self.cancel = cancel;
        self
    }

    /// Load all definitions and manifests in discovery order.
    pub async fn discover(&self) -> Result<Vec<Skill>, SkillError> {
        self.perform(async |files, host| files.discover(&host).await).await
    }

    /// Publish a versioned catalog that accepts saved references from previous listings.
    pub fn plugin(&self) -> FileSystemSkillProviderPlugin {
        FileSystemSkillProviderPlugin(self.clone())
    }
}

/// A filesystem provider whose references are revalidated at every load and resource read.
#[derive(Clone)]
pub struct FileSystemSkillProviderPlugin(FileSystemSkills);

impl FileSystemSkillProviderPlugin {
    /// Provider identity, filesystem by default.
    pub fn id(&self) -> &str {
        self.0.files.provider()
    }

    /// Discover metadata and compute its revision without loading the bodies.
    pub async fn list(&self) -> Result<FileCatalog, SkillError> {
        self.0.perform(async |files, host| files.catalog(&host).await).await
    }

    /// Read the referenced skill if it still matches a candidate from this provider.
    pub async fn load(&self, reference: &FileReference) -> Result<Option<Skill>, SkillError> {
        let Some(item) = self.0.resolve(reference).await? else {
            return Ok(None);
        };
        self.0.load(&item).await
    }

    /// Resolve a reference before reading a resource. Stale references yield None.
    pub async fn read_resource(&self, reference: &FileReference, path: &str) -> Result<Option<String>, SkillError> {
        let Some(item) = self.0.resolve(reference).await? else {
            return Ok(None);
        };
        self.0.read_resource(&item, path).await
    }
}
