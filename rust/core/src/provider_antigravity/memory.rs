//! Revision and queue identity for local and application-managed Google sign-ins.
use crate::composition::login::{AntigravityFile, LoginError, LoginRecord, transactions::CredentialStore};
use crate::run_engine::agent::Cancel;
use std::sync::{Arc, Mutex};

/// Stable identity of an in-memory store.
pub const ID: &str = "antigravity-memory-credentials";
/// Its diagnostic location.
pub const LABEL: &str = "<memory>";
/// Initial revision of a supplied document.
pub const INITIAL: &str = "0";

/// Reject obsolete writers before inspecting the proposed record. An absent
/// login uses a null expected revision and starts its first commit at one.
pub(crate) fn replace<T, E>(
    previous: Option<&str>,
    compare: impl FnOnce(Option<&str>) -> Result<(), E>,
    snapshot: impl FnOnce() -> Result<T, E>,
) -> Result<(T, String), E> {
    compare(previous)?;
    let value = snapshot()?;
    let revision = previous
        .unwrap_or(INITIAL)
        .parse::<u64>()
        .unwrap_or_default()
        .saturating_add(1);
    Ok((value, revision.to_string()))
}

/// Operations for the same login serialize, including those using different API clients.
pub fn refresh_key(login: &str) -> String {
    format!("antigravity:{login}")
}

/// Volatile Antigravity credentials. Clones share the same revision and document.
/// Use Default for an empty store. No file is created.
#[derive(Default, Clone)]
pub struct AntigravityMemoryStore(Arc<Mutex<Option<LoginRecord<AntigravityFile>>>>);

fn validate(value: &AntigravityFile) -> Result<(), LoginError> {
    let doc = serde_json::to_value(value).map_err(|_| LoginError::host("Invalid Antigravity document"))?;
    super::auth::validate(&doc)
        .map(|_| ())
        .map_err(|err| LoginError::from_fault(err.task_value()))
}

fn unavailable() -> LoginError {
    LoginError::host("Antigravity memory store is unavailable")
}

impl AntigravityMemoryStore {
    /// Validate a document and start at revision zero.
    pub fn new(value: AntigravityFile) -> Result<Self, LoginError> {
        validate(&value)?;
        let record = LoginRecord {
            value,
            revision: INITIAL.into(),
        };
        Ok(Self(Arc::new(Mutex::new(Some(record)))))
    }
}

fn check(signal: &Cancel) -> Result<(), LoginError> {
    match signal.reason() {
        Some(message) => Err(LoginError::host(message)),
        None => Ok(()),
    }
}

impl CredentialStore<AntigravityFile> for AntigravityMemoryStore {
    fn id(&self) -> &str {
        ID
    }
    fn label(&self) -> &str {
        LABEL
    }

    async fn read(&self, signal: Cancel) -> Result<Option<LoginRecord<AntigravityFile>>, LoginError> {
        check(&signal)?;
        Ok(self.0.lock().map_err(|_| unavailable())?.clone())
    }

    async fn commit(
        &self,
        value: AntigravityFile,
        expected: Option<String>,
        signal: Cancel,
    ) -> Result<String, LoginError> {
        check(&signal)?;
        let mut state = self.0.lock().map_err(|_| unavailable())?;
        let current = state.as_ref().map(|entry| entry.revision.as_str());
        let (value, revision) = replace(
            current,
            |actual| {
                super::auth::check_revision(actual, expected.as_deref())
                    .map_err(|err| LoginError::from_fault(err.task_value()))
            },
            || validate(&value).map(|()| value),
        )?;
        *state = Some(LoginRecord {
            value,
            revision: revision.clone(),
        });
        Ok(revision)
    }
}
