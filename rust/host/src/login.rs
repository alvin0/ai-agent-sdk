//! Interoperable login files for the Rust and TypeScript SDKs.
//!
//! Use an explicit path for isolated applications. Reading a file performs
//! no provider requests. A writer must supply its last observed revision.
mod antigravity;
mod codex;
mod queue;
pub use antigravity::*;
mod copilot;
mod storage;
mod tokens;
pub use crate::core::composition::login::transactions::CredentialStore;
pub use crate::core::composition::login::{
    AntigravityFile, AntigravityTokens, CodexFile, CodexTokens, CopilotFile, GitHubGrant, LoginDocument, LoginError,
    LoginField, LoginProvider, LoginRecord,
};
pub use crate::core::provider_antigravity::memory::AntigravityMemoryStore;
use crate::{TokioHost, core::composition::login::FilePlan};
pub use codex::*;
pub use copilot::*;
use std::{
    marker::PhantomData,
    path::{Path, PathBuf},
};
pub use tokens::*;
use tokio::runtime::Handle;

/// A revisioned file store. On Unix newly created directories and files have
/// modes 0700 and 0600 respectively, subject to the process umask.
pub struct LoginFile<T> {
    path: PathBuf,
    document: PhantomData<T>,
}

impl<T: LoginDocument> LoginFile<T> {
    /// Use this exact location. Does not consult the environment.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            document: PhantomData,
        }
    }

    /// Resolve a provider login relative to the current working directory.
    /// Order is explicit path, environment override, provider default.
    pub fn resolve(explicit: Option<&str>) -> Result<Self, LoginError> {
        let provider = T::PROVIDER;
        let setting = std::env::var(provider.environment()).ok();
        let location = provider.select(explicit, setting.as_deref())?;
        Self::absolute(location)
    }

    /// Resolve an account-specific path in the provider's default directory.
    pub fn account(name: &str) -> Result<Self, LoginError> {
        Self::absolute(T::PROVIDER.account_path(name)?)
    }

    fn absolute(location: String) -> Result<Self, LoginError> {
        let cwd = std::env::current_dir().map_err(|e| LoginError::host(e.to_string()))?;
        Ok(Self::at(crate::node::normalize(&cwd.join(location))))
    }

    /// Inspect the selected location without reading credentials.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read at most 1 MiB. A missing file returns None.
    pub async fn read(&self) -> Result<Option<LoginRecord<T>>, LoginError> {
        self.perform(|file, host, runtime| runtime.block_on(file.read(host)))
            .await
    }

    /// Read the current file digest without parsing the document.
    pub async fn revision(&self) -> Result<Option<String>, LoginError> {
        self.perform(|file, host, runtime| runtime.block_on(file.revision(host)))
            .await
    }

    /// Atomically create with None, or replace with the revision returned by read.
    /// Wait up to 30 seconds for the writer lock. Dropping the caller does not
    /// interrupt a commit already running on the blocking pool.
    pub async fn commit(&self, value: &T, expected: Option<&str>) -> Result<String, LoginError> {
        let value = value.clone();
        let expected = expected.map(str::to_owned);
        self.perform(move |file, host, runtime| runtime.block_on(file.commit(host, &value, expected.as_deref())))
            .await
    }

    async fn perform<R: Send + 'static>(
        &self,
        task: impl FnOnce(&FilePlan, &TokioHost, Handle) -> Result<R, LoginError> + Send + 'static,
    ) -> Result<R, LoginError> {
        let plan = self.plan()?;
        blocking(move |host, handle| task(&plan, host, handle)).await
    }

    fn plan(&self) -> Result<FilePlan, LoginError> {
        let path = self
            .path
            .to_str()
            .ok_or_else(|| LoginError::host("Credential path must be UTF-8"))?;
        Ok(FilePlan::new(T::PROVIDER, path.to_owned(), cfg!(windows)))
    }
}

async fn blocking<R: Send + 'static>(
    task: impl FnOnce(&TokioHost, Handle) -> Result<R, LoginError> + Send + 'static,
) -> Result<R, LoginError> {
    let runtime = Handle::try_current().map_err(|_| LoginError::host("Login file access requires a Tokio runtime"))?;
    tokio::task::spawn_blocking(move || {
        let host = TokioHost::new().map_err(|_| LoginError::host("Could not initialize the credential host"))?;
        task(&host, runtime)
    })
    .await
    .map_err(|_| LoginError::host("Credential file operation stopped"))?
}

pub(crate) fn timestamp(when: std::time::SystemTime) -> Result<String, LoginError> {
    use std::time::SystemTime;
    let elapsed = when
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| LoginError::host("Invalid system time"))?;
    let time = elapsed.as_secs();
    let date = crate::node::journal_runtime::date(time / 86_400);
    Ok(format!(
        "{date}T{:02}:{:02}:{:02}.{:03}Z",
        time / 3600 % 24,
        time / 60 % 60,
        time % 60,
        elapsed.subsec_millis()
    ))
}
