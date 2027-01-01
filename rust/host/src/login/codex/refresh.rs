use super::super::queue::queue;
use super::{CodexLogin, CodexTokens, LoginError, host, now};
use crate::core::{
    composition::login::enrollment::Renewal,
    io::Host,
    provider_codex::renew::{Context, Refresh, Resolve},
};
impl CodexLogin {
    /// Read the grant and automatically rotate within five minutes of JWT
    /// expiry or eight days after refresh for opaque access tokens.
    pub async fn tokens(&self) -> Result<CodexTokens, LoginError> {
        self.resolve(Renewal::IfNeeded).await
    }

    /// Force one rotation at the configured issuer. Concurrent readers of a
    /// revision adopt a fresh winner only when its login identity matches.
    pub async fn refresh(&self) -> Result<CodexTokens, LoginError> {
        self.resolve(Renewal::Force).await
    }

    /// Read the access token without refreshing, even when stale. By default [Self::tokens] refreshes it.
    pub async fn stored_tokens(&self) -> Result<CodexTokens, LoginError> {
        self.resolve(Renewal::Never).await
    }

    async fn resolve(&self, mode: Renewal) -> Result<CodexTokens, LoginError> {
        let operation = self.file.operation();
        let record = operation.read().await?;
        let label = self.file.label();
        let admission = Refresh::prepare(record, &label, host()?.now_ms(), mode)?;
        let refresh = match admission {
            Resolve::Current(tokens) => return Ok(tokens),
            Resolve::Rotate(refresh) => refresh,
        };
        let lock = queue(&format!("codex:{}", refresh.identity())).lock_owned().await;
        let login = self.login.clone();
        operation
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
