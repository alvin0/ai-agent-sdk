//! A portable backend port. The host supplies process launch, supervision and cancellation.
use super::{
    commands::{ResourceLimits, ResourceUsage, platform_chain},
    contract::{FileSystemAccess, SandboxError, SandboxExecutionPolicy},
    environment::ConfinedEnvironment,
    node::{
        self,
        profile::Profile,
        runner::{self, Probe},
    },
    policy::SandboxMode,
};
use crate::{
    io::{AbortSignal, Host},
    run_engine::agent::Cancel,
};
use serde_json::json;

type Result<T> = std::result::Result<T, SandboxError>;

/// Exact program and argv for a runner invocation. Never interpolate any argument into command text.
#[non_exhaustive]
pub struct ConfinedArgv {
    /// Confinement program.
    pub program: &'static str,
    /// Arguments in order.
    pub args: Vec<String>,
    /// Complete scrubbed environment. Replace the parent environment for every invocation.
    pub env: std::collections::BTreeMap<String, String>,
    /// Optional extra writable status descriptor. Mandatory for bubblewrap.
    pub status_fd: Option<u32>,
}

/// Raw completion and resource accounting reported by a runner.
pub struct SandboxOutput {
    /// Exit status if the process exited normally.
    pub status: Option<i32>,
    /// Captured stdout bytes.
    pub stdout: Vec<u8>,
    /// Captured stderr bytes.
    pub stderr: Vec<u8>,
    /// Resources consumed.
    pub usage: ResourceUsage,
}

/// Process capabilities required by the local sandbox. Only execute the supplied
/// runner, reserve the status descriptor and enforce the requested resource limits.
/// Both probes and commands must clear inheritance and use exactly ConfinedArgv::env.
pub trait SandboxBackend: Send + Sync {
    /// Run a short capability probe with bounded output and a deadline.
    fn probe(&self, argv: ConfinedArgv) -> Result<SandboxOutput>;
    /// Supervise the command and stop its process tree on cancellation or a limit breach.
    fn run(
        &self,
        argv: ConfinedArgv,
        limits: ResourceLimits,
        cancel: Cancel,
    ) -> impl Future<Output = Result<SandboxOutput>> + Send;
}

fn bubblewrap(args: Vec<String>) -> ConfinedArgv {
    ConfinedArgv {
        env: Default::default(),
        program: node::bwrap::PROGRAM,
        args,
        status_fd: Some(node::bwrap::STATUS_FD),
    }
}
fn seatbelt(args: Vec<String>) -> ConfinedArgv {
    ConfinedArgv {
        env: Default::default(),
        program: node::seatbelt::PROGRAM,
        args,
        status_fd: None,
    }
}

/// A verified process confinement profile compiled for a single command.
pub struct Launch(ConfinedArgv);

impl Launch {
    /// Resolve the full-enforcement backend on a supported platform. Refuse
    /// partial runners, implicit full access and incomplete alias scans.
    pub async fn prepare(
        backend: &impl SandboxBackend,
        (platform, policy, environment): (&str, &SandboxExecutionPolicy, &ConfinedEnvironment),
        argv: Vec<String>,
        (host, signal): (&impl Host, &AbortSignal),
    ) -> Result<Self> {
        if argv.first().is_none_or(String::is_empty) {
            return Err(SandboxError("Empty command".into()));
        }
        let grants = policy
            .grants()?
            .ok_or_else(|| SandboxError("Expected a confined sandbox mode".into()))?;
        if policy.baseline() == FileSystemAccess::Deny {
            return Err(SandboxError(node::local::DENY_BASELINE.into()));
        }
        let runner = select(backend, platform, policy, environment)?;
        let roots = grants.writable_roots().roots.into_iter().map(str::to_owned).collect();
        let aliases = node::aliases::scan(host, signal, roots, Default::default())
            .await
            .map_err(|e| SandboxError(e.to_string()))?;
        if !aliases.complete {
            return Err(SandboxError("Incomplete sandbox alias scan".into()));
        }
        let profile = Profile::plan(json!(policy), json!({}), aliases.aliased, &mut str::cmp)?;
        let mut command = match runner {
            "seatbelt" => node::seatbelt::profile(host, signal, profile).await.map(seatbelt),
            _ => node::bwrap::profile(host, signal, profile, "full")
                .await
                .map(bubblewrap),
        }
        .map_err(|e| SandboxError(e.to_string()))?;
        let descriptor = runner::RUNNERS
            .iter()
            .find(|item| item.id == runner)
            .ok_or_else(unavailable)?;
        command
            .args
            .extend(descriptor.separator.iter().map(|s| (*s).to_owned()));
        command.args.extend(argv);
        command.env = environment.for_runner(runner, policy.mode());
        Ok(Self(command))
    }

    /// Execute once with a supervised host port. Never retry without confinement.
    pub async fn run(
        self,
        backend: &impl SandboxBackend,
        limits: ResourceLimits,
        cancel: Cancel,
    ) -> Result<SandboxOutput> {
        if let Some(reason) = cancel.reason() {
            return Err(SandboxError(reason.to_owned()));
        }
        backend.run(self.0, limits, cancel).await
    }
}

fn unavailable() -> SandboxError {
    SandboxError("No full-enforcement sandbox runner available".into())
}

fn select(
    backend: &impl SandboxBackend,
    platform: &str,
    policy: &SandboxExecutionPolicy,
    environment: &ConfinedEnvironment,
) -> Result<&'static str> {
    for &id in platform_chain(platform) {
        let full = runner::RUNNERS
            .iter()
            .any(|runner| runner.id == id && runner.enforcement == "full");
        if full
            && runner::probe(id, |op| {
                probe(backend, op, (policy.workspace_root(), policy.mode()), environment)
            })?
        {
            return Ok(id);
        }
    }
    Err(unavailable())
}

fn probe(
    backend: &impl SandboxBackend,
    op: Probe,
    (root, mode): (&str, SandboxMode),
    environment: &ConfinedEnvironment,
) -> Result<runner::Exit> {
    let mut argv = match op {
        Probe::Version => ConfinedArgv {
            env: Default::default(),
            program: node::bwrap::PROGRAM,
            args: vec!["--version".into()],
            status_fd: None,
        },
        Probe::Bubblewrap { restricted } => {
            let variant = if restricted { "restricted" } else { "full" };
            bubblewrap(node::bwrap::probe(root, variant))
        }
        Probe::Seatbelt => seatbelt(node::seatbelt::probe().map(str::to_owned).to_vec()),
    };
    let name = if op == Probe::Seatbelt { "seatbelt" } else { "bwrap" };
    argv.env = environment.for_runner(name, mode);
    let output = backend.probe(argv)?;
    Ok(runner::Exit {
        success: output.status == Some(0),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}
