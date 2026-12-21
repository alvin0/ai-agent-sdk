use serde_json::{Value, json};

use crate::io::{AbortSignal, Host};

use super::{JsonField, effects::call};

/// An unauthorized transport stays live for the OAuth exchange. All other
/// failures release their candidate before a fallback can be started.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Candidate {
    Ready,
    Authorize,
    CloseAndRetry,
    CloseAndFail,
}

impl Candidate {
    fn from_reply(reply: &Value) -> Self {
        match reply.as_str() {
            Some("ready") => Self::Ready,
            Some("unauthorized") => Self::Authorize,
            Some("retryable") => Self::CloseAndRetry,
            _ => Self::CloseAndFail,
        }
    }
}

pub(crate) trait Connection {
    type Output;
    type Error;
    async fn attempt(&self, index: u64) -> Result<Candidate, Self::Error>;
    async fn authorize(&self) -> Result<Self::Output, Self::Error>;
    async fn close(&self) -> Result<(), Self::Error>;
    async fn fail(&self) -> Result<Self::Output, Self::Error>;
    fn ready(&self) -> Self::Output;
}

pub(crate) async fn establish<C: Connection>(client: &C, count: u64) -> Result<C::Output, C::Error> {
    for index in 0..count {
        match client.attempt(index).await? {
            Candidate::Ready => return Ok(client.ready()),
            Candidate::Authorize => return client.authorize().await,
            Candidate::CloseAndRetry => client.close().await?,
            Candidate::CloseAndFail => {
                client.close().await?;
                break;
            }
        }
    }
    client.fail().await
}

struct Port<'a, H>(&'a H, &'a AbortSignal);

impl<H: Host> Connection for Port<'_, H> {
    type Output = Value;
    type Error = Value;

    async fn attempt(&self, index: u64) -> Result<Candidate, Value> {
        call(self.0, "connectCandidate", json!(index), self.1)
            .await
            .map(|reply| Candidate::from_reply(&reply))
    }

    async fn authorize(&self) -> Result<Value, Value> {
        call(self.0, "authorizeCandidate", Value::Null, self.1).await
    }

    async fn close(&self) -> Result<(), Value> {
        call(self.0, "closeCandidate", Value::Null, self.1).await.map(drop)
    }

    async fn fail(&self) -> Result<Value, Value> {
        call(self.0, "failConnect", Value::Null, self.1).await
    }

    fn ready(&self) -> Value {
        Value::Null
    }
}

pub async fn connect(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    establish(
        &Port(host, signal),
        input.field("candidates").as_u64().unwrap_or_default(),
    )
    .await
}
