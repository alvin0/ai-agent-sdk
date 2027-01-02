//! Project instructions for an agent session. Files are read only within the configured search.
pub use crate::core::node::instructions::{
    format::{LoadedInstructionFile, RenderedInstructions, dedupe_by_content, render_instructions},
    project::{Discovery, ProjectOptions},
};
use crate::{
    Error,
    context::{ContextSection, ContextSectionScope, ResolveContext},
    core::{
        io::HostError,
        node::instructions::{
            self,
            project::{self, Project},
        },
    },
};
use std::{
    cmp::Ordering,
    path::{MAIN_SEPARATOR_STR, Path, PathBuf},
    sync::{Arc, Mutex},
};

/// Candidate names in descending priority.
pub const DEFAULT_FILE_NAMES: &[&str] = instructions::FILE_NAMES;
/// Markers used to recognize project roots.
pub const DEFAULT_PROJECT_ROOT_MARKERS: &[&str] = instructions::ROOT_MARKERS;
/// UTF-8 budget for a rendered section.
pub const DEFAULT_MAX_BYTES: u64 = instructions::MAX_BYTES;
/// Section name for project instructions.
pub const DEFAULT_SECTION_ID: &str = instructions::SECTION_ID;
/// Nested directories tracked per conversation.
pub const DEFAULT_MAX_NESTED_DIRS: u64 = instructions::MAX_NESTED_DIRS;
/// Recently used conversations retained.
pub const DEFAULT_MAX_TRACKED_SCOPES: u64 = instructions::MAX_TRACKED_SCOPES;
/// Text before the first instruction.
pub const DEFAULT_INTRO: &str = instructions::INTRO;
/// Text replacing instructions when the last file disappears.
pub const DEFAULT_RETRACTION: &str = instructions::RETRACTION;
/// One committed tool call delivered to a project resolver.
pub type InstructionToolTouch = crate::context::ContextToolTouch;

/// Select a file path from a successful non-skill call, if present.
pub fn default_file_path_from_touch(touch: &InstructionToolTouch) -> Option<String> {
    instructions::touch_path(touch.failed, &touch.raw_arguments)
}

/// Sort nested paths by depth, then by path.
pub fn by_depth_then_path(left: &str, right: &str) -> Ordering {
    instructions::compare(left, right, MAIN_SEPARATOR_STR)
}

fn utf8(path: &Path) -> Result<&str, Error> {
    path.to_str().ok_or_else(|| Error::config("Project path must be UTF-8"))
}

fn absolute(path: &Path) -> Result<PathBuf, Error> {
    let cwd = std::env::current_dir().map_err(|error| Error::config(error.to_string()))?;
    Ok(crate::node::normalize(&cwd.join(path)))
}

/// Return the directories from the project root to the working directory, inclusive.
pub fn ancestor_chain(root: impl AsRef<Path>, cwd: impl AsRef<Path>) -> Result<Vec<PathBuf>, Error> {
    let root = absolute(root.as_ref())?;
    let cwd = absolute(cwd.as_ref())?;
    Ok(project::ancestors(utf8(&root)?, utf8(&cwd)?, MAIN_SEPARATOR_STR)
        .into_iter()
        .map(PathBuf::from)
        .collect())
}

/// Return subdirectories below cwd down to the parent of a touched file.
pub fn descendant_dirs_between(cwd: impl AsRef<Path>, file: impl AsRef<Path>) -> Result<Vec<PathBuf>, Error> {
    let cwd = absolute(cwd.as_ref())?;
    let file = crate::node::normalize(&cwd.join(file));
    Ok(project::descendants(utf8(&cwd)?, utf8(&file)?, MAIN_SEPARATOR_STR)
        .into_iter()
        .map(PathBuf::from)
        .collect())
}

/// Find the nearest ancestor containing any marker. Defaults to cwd when none matches.
pub async fn find_project_root(cwd: impl AsRef<Path>, markers: &[&str]) -> Result<PathBuf, Error> {
    let cwd = absolute(cwd.as_ref())?;
    project::find_root(utf8(&cwd)?, markers, MAIN_SEPARATOR_STR, crate::node::call)
        .await
        .map(PathBuf::from)
}

type Extract = Arc<dyn Fn(&InstructionToolTouch) -> Option<String> + Send + Sync>;
type Notice = Arc<dyn Fn(u32) + Send + Sync>;

/// Read instructions from the nearest project root down to the working directory.
/// Successful file tool calls can extend the search into nested directories.
pub struct ProjectInstructions {
    cwd: PathBuf,
    extract: Extract,
    notice: Option<Notice>,
    global: Option<PathBuf>,
    /// Per-directory search policy and byte limits.
    pub options: ProjectOptions,
}

impl ProjectInstructions {
    /// Start with .git as the root marker and AGENTS.override.md before AGENTS.md.
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            extract: Arc::new(default_file_path_from_touch),
            notice: None,
            global: None,
            options: ProjectOptions::default(),
        }
    }

    /// Read one optional file before the project files. Defaults to none.
    pub fn global_file(mut self, file: impl Into<PathBuf>) -> Self {
        self.global = Some(file.into());
        self
    }

    /// Replace the default path selector. This callback also receives failed tool calls.
    pub fn file_path_from_touch(
        mut self,
        choose: impl Fn(&InstructionToolTouch) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.extract = Arc::new(choose);
        self
    }

    /// Report the nested directory ceiling once per scope. Defaults to no notification.
    pub fn on_nested_limit(mut self, notify: impl Fn(u32) + Send + Sync + 'static) -> Self {
        self.notice = Some(Arc::new(notify));
        self
    }

    /// Replace the introductory notice.
    pub fn intro(mut self, text: impl Into<String>) -> Self {
        self.options.intro = Some(text.into());
        self
    }

    /// Configure a reusable resolver with initially empty tracking.
    pub fn resolver(mut self) -> Result<InstructionResolver, Error> {
        if let Some(path) = self.global {
            self.options.global_file = Some(utf8(&path)?.to_owned());
        }
        let inner = Project::new(utf8(&self.cwd)?, self.options)?;
        Ok(InstructionResolver {
            inner: Arc::new(Mutex::new(inner)),
            extract: self.extract,
            notice: self.notice,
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
    extract: Extract,
    notice: Option<Notice>,
}

impl InstructionResolver {
    fn project(&self) -> Result<std::sync::MutexGuard<'_, Project>, Error> {
        self.inner
            .lock()
            .map_err(|_| Error::config("Project instructions unavailable"))
    }

    /// Rendered files from the most recent resolution, or empty for an evicted conversation.
    pub fn loaded_paths(&self, scope: &ContextSectionScope) -> Result<Vec<PathBuf>, Error> {
        Ok(self.project()?.loaded(scope).into_iter().map(PathBuf::from).collect())
    }

    /// Resolve one step and report the loaded paths together with the section state.
    pub async fn resolve(&self, context: ResolveContext) -> Result<Discovery, Error> {
        let mut plan = self.project()?.start(&context.scope, MAIN_SEPARATOR_STR);
        for touch in plan.touches(&context) {
            let Some(path) = (self.extract)(touch) else {
                continue;
            };
            let limit = self.project()?.track(&mut plan, &path, |args| {
                crate::node::joined(&args, true).map_err(|e| HostError::Other(e.to_string()))
            })?;
            if let (Some(notice), Some(limit)) = (&self.notice, limit) {
                notice(limit);
            }
        }
        let result = tokio::select! {
            biased;
            reason=context.cancel.cancelled()=>return Err(Error::Cancelled{reason:reason.to_owned()}),
            result=plan.discover(crate::node::call)=>result?,
        };
        self.project()?.complete(&plan, &result);
        Ok(result)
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
