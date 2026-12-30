//! Command risk and resource decisions of the sandbox policy.
use super::{contract::SandboxError, dispatch, exec, node};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Process capabilities, from observations to unknown commands.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExecCapability {
    /// Inspect state.
    Observe,
    /// Use a tool or service.
    Use,
    /// Modify resources.
    Modify,
    /// Manage services.
    ServiceControl,
    /// Install a package.
    PackageInstall,
    /// Change authority.
    Privilege,
    /// Access credentials.
    Credential,
    /// Critical system operation.
    Critical,
    /// Unrecognized operation.
    Unknown,
}

/// Recommended command policy outcome.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExecOutcome {
    /// Allow this operation.
    Allow,
    /// Allow within the scoped policy.
    AllowScoped,
    /// Ask the application for approval.
    AskApproval,
    /// Refuse this operation.
    Deny,
}

/// Classification of one command or a chain.
#[derive(Debug, Serialize, Deserialize)]
pub struct ExecClassification {
    /// Highest-risk capability.
    pub capability: ExecCapability,
    /// Default recommendation.
    pub outcome: ExecOutcome,
    /// Program selected by the classifier.
    pub program: String,
    /// Explanation for approval prompts.
    pub reason: String,
    /// Component decisions for a chain.
    pub parts: Vec<Self>,
}

/// Classify exact arguments using the standard deployment outcomes. Does not execute anything.
pub fn classify_exec(argv: &[&str]) -> Result<ExecClassification, SandboxError> {
    Ok(serde_json::from_value(exec::classify(argv))?)
}

/// Resources measured by an execution backend.
#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceUsage {
    /// Wall time, in milliseconds.
    pub wall_clock_ms: u64,
    /// Maximum resident memory in bytes.
    pub peak_memory_bytes: u64,
    /// Maximum process count.
    pub peak_processes: u32,
    /// Accumulated CPU time, in milliseconds.
    pub cpu_ms: u64,
}

/// Optional resource restrictions. No limits by default.
#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceLimits {
    /// Maximum elapsed time in milliseconds.
    pub wall_clock_ms: Option<u64>,
    /// Maximum number of processes.
    pub processes: Option<u32>,
    /// Maximum memory in bytes.
    pub memory_bytes: Option<u64>,
    /// Maximum CPU time in milliseconds.
    pub cpu_ms: Option<u64>,
}

/// Reason for resource-bound termination.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceBreach {
    /// Elapsed time exceeded.
    WallClock,
    /// Process limit exceeded.
    Processes,
    /// Memory limit exceeded.
    Memory,
    /// CPU time exceeded.
    Cpu,
}
impl ResourceLimits {
    /// Determine the first breach using the standard supervision priority.
    pub fn breached(&self, usage: &ResourceUsage) -> Result<Option<ResourceBreach>, SandboxError> {
        let selected = dispatch::resource_case(false, &json!(usage), &json!(self)).map_err(SandboxError)?;
        Ok(serde_json::from_value(selected)?)
    }
}

/// Runner names for linux, darwin or win32 in preference order. Empty for unsupported hosts.
pub fn platform_chain(platform: &str) -> &'static [&'static str] {
    node::runner::CHAINS
        .iter()
        .find(|(key, _)| *key == platform)
        .map_or(&[], |(_, chain)| *chain)
}

/// Whether the runner meets the shared minimum bubblewrap version.
pub fn is_safe_bubblewrap_version(output: &str) -> bool {
    node::bwrap_version(output)
}
