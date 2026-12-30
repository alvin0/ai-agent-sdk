//! Project instructions for an agent session. Files are read only within the configured search.
pub use crate::core::node::instructions::project::{Discovery, ProjectOptions};
use crate::{
    Error,
    context::{ContextSection, ResolveContext},
    core::{io::HostError, node::instructions::project::Project},
};
use std::{
    path::{MAIN_SEPARATOR_STR, PathBuf},
    sync::{Arc, Mutex},
};

/// Read instructions from the nearest project root down to the working directory.
/// Successful file tool calls can extend the search into nested directories.
pub struct ProjectInstructions {
    cwd: PathBuf,
    /// Per-directory search policy and byte limits.
    pub options: ProjectOptions,
}

impl ProjectInstructions {
    /// Start with .git as the root marker and AGENTS.override.md before AGENTS.md.
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            options: ProjectOptions::default(),
        }
    }

    /// Replace the introductory notice.
    pub fn intro(mut self, text: impl Into<String>) -> Self {
        self.options.intro = Some(text.into());
        self
    }

    /// Configure a reusable resolver with initially empty tracking.
    pub fn resolver(self) -> Result<InstructionResolver, Error> {
        let cwd = self
            .cwd
            .to_str()
            .ok_or_else(|| Error::config("Project path must be UTF-8"))?;
        let inner = Project::new(cwd, self.options)?;
        Ok(InstructionResolver {
            inner: Arc::new(Mutex::new(inner)),
        })
    }

    /// Create a context section using these settings.
    pub fn section(self) -> Result<ContextSection, Error> {
        self.resolver()?.section()
    }
}

/// A resolver shared across sessions. Tracked directories are scoped to agent and conversation.
#[derive(Clone)]
pub struct InstructionResolver {
    inner: Arc<Mutex<Project>>,
}

impl InstructionResolver {
    fn project(&self) -> Result<std::sync::MutexGuard<'_, Project>, Error> {
        self.inner
            .lock()
            .map_err(|_| Error::config("Project instructions unavailable"))
    }

    /// Resolve one step and report the loaded paths together with the section state.
    pub async fn resolve(&self, context: ResolveContext) -> Result<Discovery, Error> {
        let plan = self.project()?.begin(&context, MAIN_SEPARATOR_STR, |args| {
            crate::node::joined(&args, true).map_err(|e| HostError::Other(e.to_string()))
        })?;
        plan.discover(crate::node::call).await
    }

    /// Expose this resolver as the SDK project-instructions section.
    pub fn section(self) -> Result<ContextSection, Error> {
        let id = self.project()?.id().to_owned();
        let notice = self.project()?.retraction().to_owned();
        Ok(ContextSection::new(id, move |context| {
            let resolver = self.clone();
            async move { Ok(resolver.resolve(context).await?.state) }
        })
        .retraction_text(notice))
    }
}
