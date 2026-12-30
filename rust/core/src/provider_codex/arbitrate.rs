//! A grant may have been renewed or replaced while awaiting our turn, during
//! the token request, or before the final compare-and-swap.
use crate::io::{AbortSignal, Host, HostError};
use serde_json::Value;

pub(super) struct Changes {
    pub(super) revision: bool,
    pub(super) token: bool,
}

pub(super) trait Rotation {
    type Tokens;
    type Error;
    async fn latest(&mut self) -> Result<Changes, Self::Error>;
    async fn request(&mut self) -> Result<(), Self::Error>;
    async fn commit(&mut self) -> Result<Self::Tokens, Self::Error>;
    async fn winner(&self) -> Result<Self::Tokens, Self::Error>;
    fn code(error: &Self::Error) -> Option<&str>;
}

pub(super) async fn run<T: Rotation>(mut io: T) -> Result<T::Tokens, T::Error> {
    let changes = io.latest().await?;
    if changes.revision || changes.token {
        return io.winner().await;
    }
    if let Err(error) = io.request().await {
        if T::code(&error) == Some("CODEX_REAUTH_REQUIRED") && io.latest().await?.revision {
            return io.winner().await;
        }
        return Err(error);
    }
    match io.commit().await {
        Err(error) if T::code(&error) == Some("CODEX_CREDENTIAL_REVISION_CONFLICT") => {
            io.latest().await?;
            io.winner().await
        }
        result => result,
    }
}

pub(super) struct Callback<'a, H> {
    pub(super) host: &'a H,
    pub(super) snapshot: &'a Value,
    pub(super) signal: &'a AbortSignal,
}

impl<H: Host> Callback<'_, H> {
    async fn call(&self, name: &str) -> Result<Value, HostError> {
        self.signal.race(self.host.call(name, Value::Null, self.signal)).await
    }
}

impl<H: Host> Rotation for Callback<'_, H> {
    type Tokens = Value;
    type Error = HostError;

    async fn latest(&mut self) -> Result<Changes, HostError> {
        let latest = self.call("latest").await?;
        Ok(Changes {
            revision: latest.get("revision") != self.snapshot.get("revision"),
            token: latest.get("refreshToken") != self.snapshot.get("refreshToken"),
        })
    }

    async fn request(&mut self) -> Result<(), HostError> {
        self.call("request")
            .await
            .map(|_| ())
            .map_err(|error| self.signal.reason().map_or(error, HostError::Aborted))
    }

    async fn commit(&mut self) -> Result<Value, HostError> {
        self.call("commit").await
    }
    async fn winner(&self) -> Result<Value, HostError> {
        self.call("winner").await
    }

    fn code(error: &HostError) -> Option<&str> {
        if let HostError::Callback(cause) = error {
            return cause.get("code")?.as_str();
        }
        None
    }
}
