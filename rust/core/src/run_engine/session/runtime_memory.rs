//! Keep the caller's memory-store revision and write eligibility in Rust.
mod failure;
pub(super) use failure::Failure;
pub use failure::FailureFacts;

use super::agent::{Error, MemoryWrite, StoreOptions, StoredMemory};
use crate::memory::config::{BINDING_BYTES, SCOPE_BYTES, record_key};
use crate::run_engine::{EffectId, Fault, memory::Restored};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    pub(super) binding_id: String,
    pub(super) requirement: Requirement,
    pub(super) scope: Scope,
    timeout_ms: Option<u32>,
}

/// Handling when the memory store is unavailable. Choose explicitly when binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Requirement {
    /// Fail the run.
    Required,
    /// Disable persistence for the failed operation.
    BestEffort,
}

/// Choose whether a store key is isolated or explicitly shared across sessions.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Scope {
    /// Separate records per agent and conversation.
    Conversation {
        /// Nonempty store namespace.
        namespace: String,
    },
    /// Shared across sessions. Use only when this is intended.
    Fixed {
        /// Shared nonempty store key.
        key: String,
    },
}

pub(super) struct Binding {
    pub(super) id: String,
    pub(super) key: String,
    pub(super) required: bool,
    pub(super) timeout_ms: Option<u32>,
}

impl Config {
    pub(super) fn valid_id(id: &str) -> bool {
        bounded(id, BINDING_BYTES)
    }

    pub(super) fn scoped(binding_id: String, scope: Scope, requirement: Requirement) -> Result<Self, Error> {
        let config = Self {
            binding_id,
            scope,
            requirement,
            timeout_ms: None,
        };
        config
            .check()
            .map_err(|_| Error::MemoryBinding(super::agent::MemoryErrorCode::InvalidScope))?;
        Ok(config)
    }

    pub(super) fn set_timeout(&mut self, duration: std::time::Duration) -> Result<(), Error> {
        let ms = u32::try_from(duration.as_nanos().div_ceil(1_000_000))
            .map_err(|_| Error::config("invalid store timeout"))?;
        self.timeout_ms = Some(ms);
        self.check().map_err(|_| Error::config("invalid store timeout"))
    }

    pub(super) fn fixed(options: StoreOptions) -> Result<Self, Error> {
        let mut config = Self::scoped(
            "session".into(),
            Scope::Fixed { key: options.key },
            if options.required {
                Requirement::Required
            } else {
                Requirement::BestEffort
            },
        )?;
        if let Some(timeout) = options.timeout {
            config.set_timeout(timeout)?;
        }
        Ok(config)
    }

    fn check(&self) -> Result<(), Fault> {
        let name = match &self.scope {
            Scope::Fixed { key } => key,
            Scope::Conversation { namespace } => namespace,
        };
        if !Self::valid_id(&self.binding_id)
            || !bounded(name, SCOPE_BYTES)
            || self.timeout_ms.is_some_and(|ms| ms == 0 || ms > 2_147_483_647)
        {
            return Err(Fault::InvalidMemory);
        }
        Ok(())
    }

    pub(super) fn capture(self, agent: &str, conversation: &str) -> Result<Binding, Fault> {
        self.check()?;
        let key = match self.scope {
            Scope::Fixed { key } => key,
            Scope::Conversation { namespace } if valid_identity(agent) && valid_identity(conversation) => {
                serde_json::to_string(&record_key(namespace, agent, conversation)).map_err(|_| Fault::InvalidMemory)?
            }
            _ => return Err(Fault::InvalidMemory),
        };
        Ok(Binding {
            id: self.binding_id,
            key,
            required: matches!(self.requirement, Requirement::Required),
            timeout_ms: self.timeout_ms,
        })
    }
}

fn valid_identity(value: &str) -> bool {
    let (_, bytes) = crate::js_json_utf16::text_size(value);
    crate::memory::config::valid_identity(value, bytes)
}

fn bounded(value: &str, limit: usize) -> bool {
    crate::composition::string_is_bounded(value, limit)
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "action", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    Load {
        binding_id: String,
        key: String,
        max_items: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u32>,
    },
    Commit {
        binding_id: String,
        key: String,
        input: Box<MemoryWrite>,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u32>,
    },
}

#[derive(Default)]
pub(in crate::run_engine) enum State {
    #[default]
    Unloaded,
    Loading(EffectId),
    Writable(Option<Revision>),
    Committing(EffectId),
    Closed,
}

#[derive(Deserialize, Serialize)]
#[serde(try_from = "String")]
pub(in crate::run_engine) struct Revision(String);

impl Revision {
    pub(super) fn value(&self) -> String {
        self.0.clone()
    }
}

impl TryFrom<String> for Revision {
    type Error = Fault;

    fn try_from(value: String) -> Result<Self, Fault> {
        if bounded(&value, 1_024) {
            Ok(Self(value))
        } else {
            Err(Fault::InvalidMemory)
        }
    }
}

/// Read failures never acquire write eligibility. Required versus best-effort
/// belongs to the captured session configuration, outside the receipt.
#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Load {
    /// Native store data is already typed.
    #[serde(skip_deserializing)]
    Record(StoredMemory),
    Loaded {
        snapshot: Value,
        revision: String,
    },
    NotFound,
    Failed {
        facts: FailureFacts,
    },
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Save {
    Committed { revision: String },
    Failed { facts: FailureFacts },
}

pub(super) enum Loaded {
    Install(Box<Restored>),
    KeepLocal,
    Failed { failure: Failure, aborted: bool },
}

pub(super) enum Committed {
    Saved(Revision),
    Failed { failure: Failure, aborted: bool },
}

impl State {
    fn install(&mut self, revision: String, snapshot: Option<Restored>) -> Loaded {
        *self = Self::Closed;
        match (Revision::try_from(revision), snapshot) {
            (Ok(revision), Some(snapshot)) => {
                *self = Self::Writable(Some(revision));
                Loaded::Install(Box::new(snapshot))
            }
            _ => Loaded::Failed {
                failure: Failure::Load,
                aborted: false,
            },
        }
    }

    pub(super) fn invalidate(&mut self) {
        *self = Self::Closed;
    }

    pub(super) fn open(&mut self, id: EffectId) -> Result<(), Fault> {
        if !matches!(self, Self::Unloaded) {
            return Err(Fault::CompletionOrder);
        }
        *self = Self::Loading(id);
        Ok(())
    }

    pub(super) fn loaded(&mut self, id: EffectId, reply: Load) -> Result<Loaded, Fault> {
        if !matches!(self, Self::Loading(expected) if *expected == id) {
            return Err(Fault::CompletionOrder);
        }
        let value = match reply {
            Load::Loaded { snapshot, revision } => self.install(revision, serde_json::from_value(snapshot).ok()),
            Load::Record(record) => self.install(record.revision, Some(record.snapshot.0)),
            Load::NotFound => {
                *self = Self::Writable(None);
                Loaded::KeepLocal
            }
            Load::Failed { facts } => {
                *self = Self::Closed;
                Loaded::Failed {
                    failure: Failure::for_load(facts),
                    aborted: facts.caller_aborted,
                }
            }
        };
        Ok(value)
    }

    pub(super) fn revision(&self) -> Option<&Option<Revision>> {
        let Self::Writable(revision) = self else {
            return None;
        };
        Some(revision)
    }

    pub(super) fn begin_commit(&mut self, id: EffectId) -> Result<(), Fault> {
        if !matches!(self, Self::Writable(_)) {
            return Err(Fault::CompletionOrder);
        }
        *self = Self::Committing(id);
        Ok(())
    }

    pub(super) fn committed(&mut self, id: EffectId, result: Save) -> Result<Committed, Fault> {
        if !matches!(self, Self::Committing(expected) if *expected == id) {
            return Err(Fault::CompletionOrder);
        }
        *self = Self::Closed;
        let committed = match result {
            Save::Committed { revision } => match Revision::try_from(revision) {
                Ok(revision) => Committed::Saved(revision),
                Err(_) => Committed::Failed {
                    failure: Failure::Commit,
                    aborted: false,
                },
            },
            Save::Failed { facts } => Committed::Failed {
                failure: Failure::for_commit(facts),
                aborted: facts.caller_aborted,
            },
        };
        Ok(committed)
    }
}

/// Why the engine refuses the answer of a store, and whether the caller cut it off.
pub(crate) fn refusal(load: bool, result: &Value) -> Option<(&'static str, bool)> {
    let id = EffectId(0);
    let refused = |failure: Failure, aborted| Some((failure.information().0, aborted));
    if load {
        let reply = Load::deserialize(result).map(|reply| State::Loading(id).loaded(id, reply));
        match reply {
            Ok(Ok(Loaded::Install(_) | Loaded::KeepLocal)) => None,
            Ok(Ok(Loaded::Failed { failure, aborted })) => refused(failure, aborted),
            _ => refused(Failure::Load, false),
        }
    } else {
        let reply = Save::deserialize(result).map(|reply| State::Committing(id).committed(id, reply));
        match reply {
            Ok(Ok(Committed::Saved(_))) => None,
            Ok(Ok(Committed::Failed { failure, aborted })) => refused(failure, aborted),
            _ => refused(Failure::Commit, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Committed, EffectId, Failure, Fault, Load, Loaded, Revision, Save, State};

    #[test]
    fn missing_load_uses_create_only_and_cannot_commit_twice() -> Result<(), Box<dyn std::error::Error>> {
        let mut state = State::default();
        state.open(EffectId(1))?;
        assert!(matches!(
            state.loaded(EffectId(2), Load::NotFound),
            Err(Fault::CompletionOrder)
        ));
        assert!(matches!(state.loaded(EffectId(1), Load::NotFound)?, Loaded::KeepLocal));
        assert!(matches!(state.revision(), Some(None)));
        state.begin_commit(EffectId(2))?;
        let save = || Save::Committed {
            revision: "new-revision".into(),
        };
        assert!(matches!(
            state.committed(EffectId(1), save()),
            Err(Fault::CompletionOrder)
        ));
        let Committed::Saved(revision) = state.committed(EffectId(2), save())? else {
            return Err("successful commit lost its revision".into());
        };
        assert_eq!(revision.0, "new-revision");
        assert!(state.begin_commit(EffectId(3)).is_err());
        Ok(())
    }

    #[test]
    fn revision_boundary_matches_the_public_store_contract() {
        assert!(Revision::try_from("x".repeat(1_024)).is_ok());
        assert!(Revision::try_from("😀".repeat(256)).is_ok());
        assert!(Revision::try_from("😀".repeat(257)).is_err());
        assert!(Revision::try_from(" ".to_owned()).is_err());
        assert!(Revision::try_from("revision\u{feff}".to_owned()).is_err());
    }

    #[test]
    fn malformed_store_data_never_becomes_a_writable_session() -> Result<(), Fault> {
        let mut state = State::default();
        state.open(EffectId(1))?;
        let receipt: crate::run_engine::Completion = serde_json::from_str(concat!(
            r#"{"kind":"memoryStoreLoaded","id":1,"result":{"status":"loaded","revision":"r1","#,
            r#""snapshot":{"version":1,"items":[{"kind":"invalid-kind"}]}}}"#,
        ))
        .map_err(|_| Fault::InvalidMemory)?;
        let crate::run_engine::Completion::MemoryStoreLoaded { id, result } = receipt else {
            return Err(Fault::CompletionKind);
        };
        let loaded = state.loaded(id, result)?;
        assert!(matches!(
            loaded,
            Loaded::Failed {
                failure: Failure::Load,
                aborted: false
            }
        ));
        assert!(state.revision().is_none());
        Ok(())
    }
}
