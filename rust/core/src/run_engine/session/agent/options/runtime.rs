//! Configuration of a runtime-bound session. Effects use captured handles from the binding.
use super::{MemorySelection, SessionOptions, WorkLimit};
use serde::{Deserialize, Serialize};

/// Additional capabilities of a session opened through a managed runtime.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::run_engine) struct Runtime {
    prepared: bool,
    resume: bool,
    sources: u32,
    additional_sources: u32,
    lifecycle: bool,
    local_lifecycle: bool,
}

/// Work keys and host resources to install for the configured session.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Configuration {
    pub(super) identity: bool,
    resume: bool,
    pub(super) memory: MemorySelection,
    overrides: [WorkLimit; 2],
    sources: bool,
    lifecycle: bool,
}

impl SessionOptions {
    fn has_identities(&self) -> bool {
        self.tools || self.extra_tools || self.skills > 0 || self.extra_skills > 0 || self.allowed.is_some()
    }

    /// Prepared team members already passed the same identity check at admission.
    pub(in crate::run_engine) fn configuration(&self) -> Configuration {
        let runtime = self.runtime;
        Configuration {
            identity: !runtime.prepared && self.has_identities(),
            resume: runtime.resume,
            memory: self.selected_memory(),
            overrides: WorkLimit::ORDER,
            sources: runtime.sources > 0 || runtime.additional_sources > 0,
            lifecycle: runtime.lifecycle || runtime.local_lifecycle,
        }
    }
}
