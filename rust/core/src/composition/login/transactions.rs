//! Revisioned application stores and file-backed login plans.
use super::{FilePlan, LoginDocument, LoginError, LoginRecord};
use crate::{io::Host, run_engine::agent::Cancel};
use std::{future::Future, pin::Pin, sync::Arc};

/// An application-managed login store. Use a distinct store for each provider and account.
/// Read and commit may overlap. Compare and replace atomically in commit, including
/// when the expected revision is absent. Never include credentials in id, label or errors.
pub trait CredentialStore<T: LoginDocument>: Send + Sync + 'static {
    /// Stable store identity.
    fn id(&self) -> &str;

    /// Human-readable location for diagnostics. Defaults to the store id.
    fn label(&self) -> &str {
        self.id()
    }

    /// Return one snapshot and its opaque revision. None means the store is empty.
    fn read(&self, signal: Cancel) -> impl Future<Output = Result<Option<LoginRecord<T>>, LoginError>> + Send;

    /// Replace the version that was read, or create only when empty if expected is None.
    /// Return the new revision. A conflict must leave the previous record untouched.
    /// The operation signal may already be cancelled after a refresh. The store
    /// can check it before persisting or finish a write on its own lifetime.
    fn commit(
        &self,
        value: T,
        expected: Option<String>,
        signal: Cancel,
    ) -> impl Future<Output = Result<String, LoginError>> + Send;
}

type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, LoginError>> + Send + 'a>>;

trait Erased<T>: Send + Sync {
    fn label(&self) -> &str;
    fn read(&self, signal: Cancel) -> Pending<'_, Option<LoginRecord<T>>>;
    fn commit(&self, value: T, expected: Option<String>, signal: Cancel) -> Pending<'_, String>;
}

impl<T: LoginDocument, S: CredentialStore<T>> Erased<T> for S {
    fn label(&self) -> &str {
        CredentialStore::label(self)
    }
    fn read(&self, signal: Cancel) -> Pending<'_, Option<LoginRecord<T>>> {
        Box::pin(CredentialStore::read(self, signal))
    }
    fn commit(&self, value: T, expected: Option<String>, signal: Cancel) -> Pending<'_, String> {
        Box::pin(CredentialStore::commit(self, value, expected, signal))
    }
}

/// A typed reference to a caller store. Clones share the original store.
#[derive(Clone)]
pub struct Application<T>(Arc<dyn Erased<T>>);

impl<T: LoginDocument> Application<T> {
    /// Bind a store without reading it.
    pub fn new(store: impl CredentialStore<T>) -> Self {
        Self(Arc::new(store))
    }

    /// Location to use in diagnostics.
    pub fn label(&self) -> &str {
        self.0.label()
    }

    /// Read the current login, if present.
    pub async fn read(&self, signal: Cancel) -> Result<Option<LoginRecord<T>>, LoginError> {
        self.0.read(signal).await
    }

    /// Compare and replace one login. None creates only if absent.
    pub async fn commit(&self, value: &T, expected: Option<&str>, signal: Cancel) -> Result<String, LoginError> {
        self.0.commit(value.clone(), expected.map(str::to_owned), signal).await
    }
}

/// Storage selected for one login, including reads during refresh.
pub enum LoginPlan<T> {
    /// Read and write using the interoperable file format.
    File(FilePlan),
    /// Dispatch to an application-owned store.
    Custom(Application<T>, Cancel),
}

impl<T: LoginDocument> LoginPlan<T> {
    /// Read a snapshot only if a login already exists.
    pub async fn read(&self, host: &impl Host) -> Result<Option<LoginRecord<T>>, LoginError> {
        match self {
            Self::File(plan) => plan.read(host).await,
            Self::Custom(store, signal) => pending(signal, store.read(signal.clone())).await,
        }
    }

    /// Replace only the expected revision.
    pub async fn commit(&self, host: &impl Host, value: &T, expected: Option<&str>) -> Result<String, LoginError> {
        match self {
            Self::File(plan) => plan.commit(host, value, expected).await,
            Self::Custom(store, signal) => pending(signal, store.commit(value, expected, signal.clone())).await,
        }
    }
}

async fn pending<T>(signal: &Cancel, task: impl Future<Output = Result<T, LoginError>>) -> Result<T, LoginError> {
    use futures_util::future::{Either, select};
    use std::pin::pin;
    // Deliver the operation signal even if cancellation won during the token exchange.
    match select(pin!(task), pin!(signal.cancelled())).await {
        Either::Left((reply, _)) => reply,
        Either::Right(_) => Err(LoginError::host("Login operation stopped")),
    }
}
