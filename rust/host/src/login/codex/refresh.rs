use super::super::queue::queue;
use super::{CodexLogin, CodexTokens, LoginError, host, now};
use crate::core::{
    io::Host,
    provider_codex::renew::{Context, Refresh, Resolve},
};
impl CodexLogin {
    /// Read the grant and automatically rotate within five minutes of JWT
    /// expiry or eight days after refresh for opaque access tokens.
    pub async fn tokens(&self) -> Result<CodexTokens, LoginError> {
        self.resolve(false).await
    }

    /// Force one rotation at the configured issuer. Concurrent readers of a
    /// revision adopt a fresh winner only when its login identity matches.
    pub async fn refresh(&self) -> Result<CodexTokens, LoginError> {
        self.resolve(true).await
    }

    async fn resolve(&self, force: bool) -> Result<CodexTokens, LoginError> {
        let record = self.file.read().await?;
        let label = self.file.path().to_string_lossy();
        let admission = Refresh::prepare(record, &label, host()?.now_ms(), force)?;
        let refresh = match admission {
            Resolve::Current(tokens) => return Ok(tokens),
            Resolve::Rotate(refresh) => refresh,
        };
        let lock = queue(&format!("codex:{}", refresh.identity())).lock_owned().await;
        let login = self.login.clone();
        self.file
            .perform(move |file, host, runtime| {
                let _guard = lock;
                runtime.block_on(refresh.execute(
                    Context {
                        file,
                        host,
                        login: &login,
                    },
                    now,
                ))
            })
            .await
    }
}
