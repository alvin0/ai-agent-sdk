//! The store owns atomicity. The engine owns admission, replay, execution and commit order.
//! Ports supply the host's operation and result values. The engine never replays a claim.
use super::Error;

pub(crate) enum Receipt<T> {
    Claimed,
    Saved(T),
}

/// A missing code on an arbitrary backend error never makes an operation retryable.
#[derive(Clone, Copy)]
pub(crate) enum Rejection {
    InvalidId,
    Aborted,
    InvalidInput,
    Conflict,
    CancelledAfterClaim,
    Unknown,
}

impl Rejection {
    pub(crate) const fn diagnostic(self) -> (&'static str, &'static str) {
        match self {
            Self::InvalidId => ("INVALID_OPERATION_ID", "invalid operation identity"),
            Self::Aborted => ("TOOL_ABORTED", "execution cancelled"),
            Self::InvalidInput => (
                "INVALID_OPERATION_INPUT",
                "durable operation input must be lossless JSON",
            ),
            Self::Conflict => ("OPERATION_ID_CONFLICT", "operation identity conflicts with saved input"),
            Self::CancelledAfterClaim => (
                "OPERATION_OUTCOME_UNKNOWN",
                "execution cancelled after claim; reconcile operation",
            ),
            Self::Unknown => (
                "OPERATION_OUTCOME_UNKNOWN",
                "operation outcome is unknown; reconcile before retrying",
            ),
        }
    }
}

impl From<Rejection> for Error {
    fn from(fault: Rejection) -> Self {
        let (code, message) = fault.diagnostic();
        Self::Tool {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// Read the id separately. Invalid identifiers fail before any argument or identity snapshot.
pub(crate) trait Port {
    type Error;
    type Id;
    type Operation;
    type Reply;
    type Saved;
    fn reject(&self, why: Rejection) -> Self::Error;
    fn identifier(&self) -> Result<(Self::Id, Option<f64>), Self::Error>;
    fn snapshot(&self, id: Self::Id) -> Result<Self::Operation, Self::Error>;
    fn aborted(&self) -> Result<bool, Self::Error>;
    fn durable(&self) -> Result<bool, Self::Error>;
    fn lossless(&self, operation: &Self::Operation) -> Result<bool, Self::Error>;
    async fn claim(&mut self, operation: &Self::Operation) -> Result<Receipt<Self::Saved>, Self::Error>;
    fn matches(&self, operation: &Self::Operation, old: &Self::Saved) -> Result<bool, Self::Error>;
    fn recovered(&self, old: Self::Saved) -> Result<Option<Self::Reply>, Self::Error>;
    async fn execute(&mut self, operation: &Self::Operation) -> Result<Self::Reply, Self::Error>;
    async fn complete(&mut self, operation: &Self::Operation, reply: &Self::Reply) -> Result<(), Self::Error>;
}

pub(crate) async fn drive<P: Port>(mut port: P) -> Result<P::Reply, P::Error> {
    let (id, units) = port.identifier()?;
    if !units.is_some_and(|units| (1.0..=512.0).contains(&units)) {
        return Err(port.reject(Rejection::InvalidId));
    }
    let operation = port.snapshot(id)?;
    if port.aborted()? {
        return Err(port.reject(Rejection::Aborted));
    }
    if port.durable()? {
        if !port.lossless(&operation)? {
            return Err(port.reject(Rejection::InvalidInput));
        }
        if let Receipt::Saved(old) = port.claim(&operation).await? {
            if !port.matches(&operation, &old)? {
                return Err(port.reject(Rejection::Conflict));
            }
            return port.recovered(old)?.ok_or_else(|| port.reject(Rejection::Unknown));
        }
    }
    if port.aborted()? {
        return Err(port.reject(Rejection::CancelledAfterClaim));
    }
    let reply = port.execute(&operation).await?;
    port.complete(&operation, &reply).await?;
    Ok(reply)
}
