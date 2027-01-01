//! Google browser sign-in and revision-aware renewal.
use super::{AntigravityFile, LoginError, LoginFile, queue::queue, timestamp};
use super::{CredentialStore, storage::Store};
pub use crate::core::provider_antigravity::login::{
    Account, AntigravityAuthorization, AntigravityIdentity, AntigravityOptions,
};
use crate::core::provider_antigravity::memory::refresh_key;
use crate::{
    TokioHost,
    core::provider_antigravity::login::{Admission, LoginContext},
};

/// Google authorization, project discovery and refresh using an explicit file.
/// Requests time out after 30 seconds and read up to one MiB by default.
/// Once started on the blocking pool a transaction runs to completion.
pub struct AntigravityLogin {
    file: Store<AntigravityFile>,
    settings: AntigravityOptions,
}

impl AntigravityLogin {
    /// The same root and OAuth options used by project discovery.
    pub fn options(&self) -> &AntigravityOptions {
        &self.settings
    }

    /// Bind the credential store. A client id is needed only for sign-in.
    pub fn new(file: LoginFile<AntigravityFile>, settings: AntigravityOptions) -> Self {
        Self::bind(Store::File(file), settings)
    }

    /// Use an application-managed store with the same defaults and revision checks as a file.
    pub fn with_store(store: impl CredentialStore<AntigravityFile>, settings: AntigravityOptions) -> Self {
        Self::bind(Store::custom(store), settings)
    }

    fn bind(file: Store<AntigravityFile>, settings: AntigravityOptions) -> Self {
        Self { file, settings }
    }

    /// Start a browser login. The application opens the returned URL and
    /// receives the callback at its loopback HTTP address.
    pub fn authorize(&self, redirect: &str) -> Result<AntigravityAuthorization, LoginError> {
        let host = TokioHost::new().map_err(|_| LoginError::host("Could not initialize Google sign-in"))?;
        AntigravityAuthorization::start(&host, &self.settings, redirect)
    }

    /// Finish the browser flow with the redirect URL or its query string.
    /// An authorization is single use and expires in 15 minutes.
    pub async fn complete(
        &self,
        auth: &AntigravityAuthorization,
        callback: &str,
    ) -> Result<AntigravityIdentity, LoginError> {
        let options = self.settings.clone();
        let auth = auth.clone();
        let query = callback.to_owned();
        self.file
            .operation()
            .perform(move |file, host, runtime| {
                let context = LoginContext {
                    file,
                    host,
                    options: &options,
                };
                runtime.block_on(auth.finish(context, &query, || timestamp(std::time::SystemTime::now())))
            })
            .await
    }

    /// Load credentials, rotating when one minute or less remains.
    /// Simultaneous readers of a stale login share its renewal.
    pub async fn credentials(&self) -> Result<AntigravityFile, LoginError> {
        let options = self.settings.clone();
        let operation = self.file.operation();
        let admission = operation
            .perform(move |file, host, runtime| {
                runtime.block_on(
                    LoginContext {
                        file,
                        host,
                        options: &options,
                    }
                    .admit(),
                )
            })
            .await?;
        let renewal = match admission {
            Admission::Current(file) => return Ok(file),
            Admission::Renew(renewal) => renewal,
        };
        let lock = queue(&refresh_key(renewal.identity())).lock_owned().await;
        let options = self.settings.clone();
        operation
            .perform(move |file, host, runtime| {
                let _guard = lock;
                runtime.block_on(renewal.execute(LoginContext {
                    file,
                    host,
                    options: &options,
                }))
            })
            .await
    }
}
