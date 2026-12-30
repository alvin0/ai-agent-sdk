//! Explicit local processes, HTTP hooks and per-project settings. No hooks run by default.
//! Only load settings from trusted sources. A command runs with the privileges and environment of this process.
mod command;
mod http;
mod settings;
pub use crate::core::node::hooks::native::{HookDiagnostic, Shell};
use crate::{
    Error, HookInput, HookOutput,
    core::node::hooks::native::{Bounds, Payload, TransportKind},
};
pub use command::CommandHook;
pub use http::HttpHook;
pub use settings::{HookRegistration, HooksSettings, LoadHooksSettingsOptions, load_hooks_settings};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Default)]
struct Options {
    bounds: Bounds,
    project: Option<PathBuf>,
    diagnostic: Option<Arc<dyn Fn(HookDiagnostic) + Send + Sync>>,
}

impl Options {
    fn cwd(&self) -> Result<PathBuf, Error> {
        self.project
            .as_ref()
            .map_or_else(std::env::current_dir, std::path::absolute)
            .map_err(|error| Error::host(error.to_string()))
    }

    fn report(&self, issue: HookDiagnostic) {
        if let Some(report) = &self.diagnostic {
            report(issue);
        }
    }

    async fn wait<Fut: Future<Output = Result<HookOutput, Error>>>(
        &self,
        kind: TransportKind,
        input: &HookInput,
        operation: impl FnOnce(u64) -> Fut,
    ) -> Result<HookOutput, Error> {
        let (time, limit) = self.bounds.resolve()?;
        tokio::select! {
            biased;
            _=input.cancel.cancelled()=>Err(kind.aborted()),
            answer=tokio::time::timeout(time,operation(limit))=>answer.map_err(|_|kind.timeout(time))?,
        }
    }
}
