//! The sandbox contract, deployment policy, approvals and supervised process port.
//! Requires the companion-sandbox feature.
#[cfg(unix)]
use crate::core::sandbox::sampling::sample_interval;
pub use crate::core::sandbox::{
    backend::{ConfinedArgv, SandboxBackend, SandboxOutput},
    commands::*,
    contract::*,
};
pub use crate::core::sandbox::{
    environment::ConfinedEnvironment,
    sampling::{parse_cpu_time, sandbox_child_started},
};
use crate::{
    Cancel, TokioHost,
    core::{io::AbortController, sandbox::backend::Launch},
};
use std::sync::Arc;
#[cfg(unix)]
mod process;
#[cfg(unix)]
pub use process::ProcessSupervisor;

/// A local sandbox using a host-provided process supervisor. The runner is chosen
/// per operation. No unconfined or partially confined fallback is permitted.
pub struct LocalSandbox<B> {
    platform: String,
    environment: Option<ConfinedEnvironment>,
    backend: Arc<B>,
}

impl<B: SandboxBackend + 'static> LocalSandbox<B> {
    /// Probe for full confinement on linux, darwin or win32 at execution time.
    pub fn new(platform: impl Into<String>, backend: B) -> Self {
        Self {
            platform: platform.into(),
            environment: None,
            backend: Arc::new(backend),
        }
    }

    /// Provide source variables and a forwarding policy. By default, the source
    /// is the host environment at launch and only non-secret baseline names pass.
    pub fn environment(mut self, environment: ConfinedEnvironment) -> Self {
        self.environment = Some(environment);
        self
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
        let environment = self.environment.clone().unwrap_or_else(|| {
            ConfinedEnvironment::new(
                std::env::vars_os()
                    .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))),
            )
        });
        let supervisor = self.backend.clone();
        let runtime = tokio::runtime::Handle::current();
        let prepare = tokio::task::spawn_blocking(move || {
            runtime.block_on(async move {
                let host = TokioHost::new().map_err(|e| SandboxError(e.to_string()))?;
                let signal = AbortController::new().signal();
                Launch::prepare(
                    supervisor.as_ref(),
                    (&platform, &policy, &environment),
                    argv,
                    (&host, &signal),
                )
                .await
            })
        });
        let plan = tokio::select! {
            reason=cancel.cancelled()=>return Err(SandboxError(reason.to_owned())),
            result=prepare=>result.map_err(|e|SandboxError(e.to_string()))??,
        };
        plan.run(self.backend.as_ref(), limits, cancel).await
    }
}
