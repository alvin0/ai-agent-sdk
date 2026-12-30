//! The sandbox contract, deployment policy, approvals and supervised process port.
//! Requires the companion-sandbox feature.
pub use crate::core::sandbox::{
    backend::{ConfinedArgv, SandboxBackend, SandboxOutput},
    commands::*,
    contract::*,
};
use crate::{
    Cancel, TokioHost,
    core::{io::AbortController, sandbox::backend::Launch},
};
use std::sync::Arc;

/// A local sandbox using a host-provided process supervisor. The runner is chosen
/// per operation. No unconfined or partially confined fallback is permitted.
pub struct LocalSandbox<B> {
    platform: String,
    backend: Arc<B>,
}

impl<B: SandboxBackend + 'static> LocalSandbox<B> {
    /// Probe for full confinement on linux, darwin or win32 at execution time.
    pub fn new(platform: impl Into<String>, backend: B) -> Self {
        Self {
            platform: platform.into(),
            backend: Arc::new(backend),
        }
    }

    /// Execute one admitted command with an explicit deployment policy and limits.
    /// The supervisor must provide isolated environment variables and any status pipe.
    pub async fn run(
        &self,
        policy: SandboxExecutionPolicy,
        (argv, limits): (Vec<String>, ResourceLimits),
        cancel: Cancel,
    ) -> Result<SandboxOutput, SandboxError> {
        if let Some(reason) = cancel.reason() {
            return Err(SandboxError(reason.to_owned()));
        }
        let platform = self.platform.clone();
        let supervisor = self.backend.clone();
        let runtime = tokio::runtime::Handle::current();
        let prepare = tokio::task::spawn_blocking(move || {
            runtime.block_on(async move {
                let host = TokioHost::new().map_err(|e| SandboxError(e.to_string()))?;
                let signal = AbortController::new().signal();
                Launch::prepare(supervisor.as_ref(), (&platform, &policy), argv, (&host, &signal)).await
            })
        });
        let plan = tokio::select! {
            reason=cancel.cancelled()=>return Err(SandboxError(reason.to_owned())),
            result=prepare=>result.map_err(|e|SandboxError(e.to_string()))??,
        };
        plan.run(self.backend.as_ref(), limits, cancel).await
    }
}
