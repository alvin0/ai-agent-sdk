//! Bearer authentication for a single MCP origin.
use super::{super::lifecycle, McpError};
use std::pin::Pin;

type Task<T> = Pin<Box<dyn Future<Output = Result<T, McpError>> + Send>>;
type Renew = Box<dyn Fn(Challenge) -> Task<()> + Send + Sync>;

/// Authentication failure that calls for an application action.
#[derive(Debug)]
#[non_exhaustive]
pub struct Authorization {
    /// Authentication mechanism in use.
    pub kind: &'static str,
    /// Reason reported by the protocol.
    pub reason: &'static str,
    pub(super) status: &'static str,
}

/// A refusal received from the admitted MCP origin.
#[non_exhaustive]
pub struct Challenge {
    /// HTTP status code.
    pub status: u16,
    /// WWW-Authenticate challenge if supplied.
    pub authenticate: Option<String>,
}

/// Obtain a fresh bearer token for each request. Tokens are never cached by this client.
pub struct BearerAuth {
    token: Box<dyn Fn() -> Task<Option<String>> + Send + Sync>,
    renew: Option<Renew>,
}
impl BearerAuth {
    /// Resolve the current token, or return None to omit the header. Renewal is disabled by default.
    pub fn new<F>(token: impl Fn() -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Result<Option<String>, McpError>> + Send + 'static,
    {
        Self {
            token: Box::new(move || Box::pin(token())),
            renew: None,
        }
    }
    /// Invoke the callback on the first challenge, then replay once with a freshly resolved token.
    pub fn on_unauthorized<F>(mut self, renew: impl Fn(Challenge) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Result<(), McpError>> + Send + 'static,
    {
        self.renew = Some(Box::new(move |input| Box::pin(renew(input))));
        self
    }
    pub(super) async fn header(&self) -> Result<Option<String>, McpError> {
        Ok((self.token)().await?.map(|token| format!("Bearer {token}")))
    }
}

pub(super) async fn challenge(auth: Option<&BearerAuth>, status: u16, header: Option<&str>) -> Result<bool, McpError> {
    if status != 401 {
        return Ok(false);
    }
    if let Some(renew) = auth.and_then(|a| a.renew.as_ref()) {
        renew(Challenge {
            status,
            authenticate: header.map(str::to_owned),
        })
        .await?;
        return Ok(true);
    }
    let kind = if auth.is_some() { "bearer" } else { "unknown" };
    let (status, reason, _) = lifecycle::classify(kind, false);
    let mut error = McpError::new("MCP authentication failed");
    error.authorization = Some(Authorization { kind, status, reason });
    Err(error)
}
