//! Keep the caller's memory-store revision and write eligibility in Rust.
use crate::run_engine::{
    EffectId, Fault,
    memory::{Restored, Snapshot},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    binding_id: String,
    requirement: Requirement,
    scope: Scope,
    timeout_ms: Option<u32>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Requirement {
    Required,
    BestEffort,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum Scope {
    Conversation { namespace: String },
    Fixed { key: String },
}

pub(super) struct Binding {
    pub(super) id: String,
    pub(super) key: String,
    pub(super) required: bool,
    pub(super) timeout_ms: Option<u32>,
}

impl Config {
    pub(super) fn capture(self, agent: &str, conversation: &str) -> Result<Binding, Fault> {
        if !bounded(&self.binding_id, 256) || self.timeout_ms.is_some_and(|ms| ms == 0 || ms > 2_147_483_647) {
            return Err(Fault::InvalidMemory);
        }
        let key = match self.scope {
            Scope::Fixed { key } if bounded(&key, 8_192) => key,
            Scope::Conversation { namespace }
                if bounded(&namespace, 8_192) && valid_identity(agent) && valid_identity(conversation) =>
            {
                serde_json::to_string(&("ai-agent-sdk-memory", 1, namespace, agent, conversation))
                    .map_err(|_| Fault::InvalidMemory)?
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
    bytes > 0 && bytes <= 8_192
}

fn bounded(value: &str, limit: usize) -> bool {
    let (_, bytes) = crate::js_json_utf16::text_size(value);
    bytes > 0 && bytes <= limit && crate::provider_http::policy::js_trim(value) == value
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "action", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    Load {
        key: String,
        max_items: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u32>,
    },
    Commit {
        key: String,
        input: Box<RawValue>,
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

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FailureFacts {
    caller_aborted: bool,
    operation_aborted: bool,
    dispatched: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Failure {
    Load,
    Commit,
    Aborted,
    LoadTimeout,
    CommitTimeout,
    CommitUnknown,
}

impl Failure {
    pub(super) const fn information(self) -> (&'static str, &'static str) {
        match self {
            Self::Load => ("MEMORY_LOAD_FAILED", "Memory load did not complete"),
            Self::Commit => ("MEMORY_COMMIT_FAILED", "Memory commit did not complete"),
            Self::Aborted => ("RUNTIME_OPERATION_ABORTED", "Memory operation was aborted"),
            Self::LoadTimeout => ("MEMORY_LOAD_TIMEOUT", "Memory load exceeded its deadline"),
            Self::CommitTimeout => (
                "MEMORY_COMMIT_TIMEOUT",
                "Memory commit exceeded its deadline before dispatch",
            ),
            Self::CommitUnknown => (
                "MEMORY_COMMIT_OUTCOME_UNKNOWN",
                "Memory commit outcome is unknown after cancellation or deadline",
            ),
        }
    }

    fn for_load(facts: FailureFacts) -> Self {
        match (facts.operation_aborted, facts.caller_aborted) {
            (false, _) => Self::Load,
            (true, false) => Self::LoadTimeout,
            (true, true) => Self::Aborted,
        }
    }

    fn for_commit(facts: FailureFacts) -> Self {
        match (facts.operation_aborted, facts.dispatched, facts.caller_aborted) {
            (false, _, _) => Self::Commit,
            (true, true, _) => Self::CommitUnknown,
            (true, false, true) => Self::Aborted,
            (true, false, false) => Self::CommitTimeout,
        }
    }
}

/// Read failures never acquire write eligibility. Required versus best-effort
/// belongs to the captured session configuration, outside the receipt.
#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Load {
    Loaded { snapshot: Value, revision: String },
    NotFound,
    Failed { facts: FailureFacts },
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Commit<'a> {
    pub(super) snapshot: Snapshot<'a>,
    pub(super) expected_revision: &'a Option<Revision>,
}

impl State {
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
            Load::Loaded { snapshot, revision } => {
                *self = Self::Closed;
                match (Revision::try_from(revision), serde_json::from_value(snapshot)) {
                    (Ok(revision), Ok(snapshot)) => {
                        *self = Self::Writable(Some(revision));
                        Loaded::Install(Box::new(snapshot))
                    }
                    _ => Loaded::Failed {
                        failure: Failure::Load,
                        aborted: false,
                    },
                }
            }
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

#[cfg(test)]
mod tests {
    use super::{Committed, EffectId, Failure, FailureFacts, Fault, Load, Loaded, Revision, Save, State};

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
    fn memory_cancellation_is_classified_at_the_actual_dispatch_boundary() {
        for caller in [false, true] {
            let before = FailureFacts {
                caller_aborted: caller,
                operation_aborted: true,
                dispatched: false,
            };
            let after = FailureFacts {
                dispatched: true,
                ..before
            };
            assert_eq!(
                Failure::for_commit(before).information().0,
                if caller {
                    "RUNTIME_OPERATION_ABORTED"
                } else {
                    "MEMORY_COMMIT_TIMEOUT"
                }
            );
            assert_eq!(
                Failure::for_commit(after).information().0,
                "MEMORY_COMMIT_OUTCOME_UNKNOWN"
            );
            assert_eq!(
                Failure::for_load(after).information().0,
                if caller {
                    "RUNTIME_OPERATION_ABORTED"
                } else {
                    "MEMORY_LOAD_TIMEOUT"
                }
            );
        }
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
