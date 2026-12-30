//! Typed sandbox requests, deployment limits and explicit escalation capabilities.
pub use super::policy::SandboxMode;
use super::{grants, policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;

type Result<T> = std::result::Result<T, SandboxError>;

/// A policy rejection, expired approval, or unavailable runner.
#[derive(Debug)]
pub struct SandboxError(pub String);
impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for SandboxError {}
impl From<serde_json::Error> for SandboxError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

/// Filesystem authority, applied by most specific matching path.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileSystemAccess {
    /// Inaccessible.
    Deny,
    /// Read only.
    Read,
    /// Read and write.
    Write,
}

/// A path grant or restriction.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileSystemEntry {
    /// Filesystem path.
    pub path: String,
    /// Maximum access.
    pub access: FileSystemAccess,
}

impl FileSystemEntry {
    /// Grant the specified authority for one path.
    pub fn new(path: impl Into<String>, access: FileSystemAccess) -> Self {
        Self {
            path: path.into(),
            access,
        }
    }
}

/// Network ceiling.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkMode {
    /// Deny network access.
    Deny,
    /// Permit only local loopback.
    Loopback,
    /// No additional network restriction.
    AllowAll,
}

/// Deployment defaults. Only trusted configuration should supply these values.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SandboxPolicyDefaults {
    /// Deployment mode ceiling.
    pub mode: SandboxMode,
    /// Absolute workspace root.
    pub workspace_root: String,
    /// Additional configured path grants. Empty by default.
    pub entries: Vec<FileSystemEntry>,
    /// Fallback access, read by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<FileSystemAccess>,
    /// Network ceiling, unrestricted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkMode>,
}

/// Settings for one call. All unset values inherit the deployment or session policy.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SandboxPolicyRequest {
    /// Requested mode. May narrow the session mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<SandboxMode>,
    /// Trusted session override for the deployment ceiling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_mode: Option<SandboxMode>,
    /// Trusted session workspace root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Narrowing path restrictions. Empty by default.
    pub entries: Vec<FileSystemEntry>,
    /// Requested network mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkMode>,
    /// Optional session attribution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// Lifetime of an explicit escalation.
#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalScope {
    /// Consumed on first presentation, the default.
    #[default]
    SingleCall,
    /// Reusable within a session until expiration.
    Session,
}

/// An escalation chosen by the application. Absent fields add no authority.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SandboxApprovalGrant {
    /// Optional mode override.
    pub mode: Option<SandboxMode>,
    /// Optional network override.
    pub network: Option<NetworkMode>,
    /// Approved path additions.
    pub entries: Vec<FileSystemEntry>,
    /// Absolute expiration in Unix milliseconds. No deadline by default.
    pub expires_at: Option<u64>,
    /// Consumption rule. Defaults to single call.
    pub scope: ApprovalScope,
    /// Optional human justification.
    pub justification: Option<String>,
}

/// A non-clonable, non-deserializable approval. Keep session grants with their owning session.
pub struct SandboxApproval {
    grant: SandboxApprovalGrant,
    spent: bool,
}

impl SandboxApproval {
    /// Mint a capability after the application approves escalation.
    pub fn new(grant: SandboxApprovalGrant) -> Self {
        Self { grant, spent: false }
    }
    /// Whether this capability was consumed.
    pub fn spent(&self) -> bool {
        self.spent
    }

    fn present(&mut self, now: u64) -> Result<Value> {
        let grant = json!(self.grant);
        let facts = policy::Approval {
            expires: grant.get("expiresAt").and_then(Value::as_f64),
            spent: self.spent,
            scope: grant.get("scope").and_then(Value::as_str),
        };
        self.spent = policy::approval(Some(facts), json!(now).as_f64()).map_err(SandboxError)?;
        Ok(grant)
    }
}

impl SandboxPolicyDefaults {
    /// Configure an explicit mode and root without additional grants.
    pub fn new(root: impl Into<String>, mode: SandboxMode) -> Self {
        Self {
            workspace_root: root.into(),
            mode,
            entries: Vec::new(),
            baseline: None,
            network: None,
        }
    }

    /// Resolve one operation. Supply the host clock in Unix milliseconds.
    /// Approval consumption precedes request validation.
    pub fn resolve(
        &self,
        request: SandboxPolicyRequest,
        approval: Option<&mut SandboxApproval>,
        now: u64,
    ) -> Result<SandboxExecutionPolicy> {
        let grant = approval.map(|token| token.present(now)).transpose()?;
        let result =
            policy::resolve(&json!(request), &json!(self), grant.as_ref(), &mut str::cmp).map_err(SandboxError)?;
        Ok(SandboxExecutionPolicy(serde_json::from_value(result)?))
    }
}

/// The effective filesystem and network authority for one execution.
#[derive(Serialize)]
#[serde(transparent)]
pub struct SandboxExecutionPolicy(Resolved);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resolved {
    mode: SandboxMode,
    workspace_root: String,
    network: NetworkMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    baseline: Option<FileSystemAccess>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    entries: Option<Vec<FileSystemEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    restrictions: Option<Vec<FileSystemEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approved_entries: Option<Vec<FileSystemEntry>>,
}

impl SandboxExecutionPolicy {
    /// Resolved mode.
    pub fn mode(&self) -> SandboxMode {
        self.0.mode
    }
    /// Resolved network authority.
    pub fn network(&self) -> NetworkMode {
        self.0.network
    }
    /// Normalized absolute workspace.
    pub fn workspace_root(&self) -> &str {
        &self.0.workspace_root
    }

    /// Fallback access outside configured paths. Read by default.
    pub fn baseline(&self) -> FileSystemAccess {
        self.0
            .baseline
            .unwrap_or_else(|| serde_json::from_value(json!(grants::BASELINE)).unwrap_or(FileSystemAccess::Deny))
    }
    /// Compute the ordered filesystem fence. Full access has no fence.
    pub fn grants(&self) -> Result<Option<Grants>> {
        if !policy::confined(&json!(self.0.mode)) {
            return Ok(None);
        }
        let raw = grants::plan(serde_json::from_value(json!(self))?, Default::default(), &mut str::cmp);
        let layers = serde_json::from_value(json!(raw))?;
        let baseline = self
            .0
            .baseline
            .map_or_else(|| json!(grants::BASELINE), |access| json!(access));
        Ok(Some(Grants { raw, layers, baseline }))
    }
}

/// Reason a filesystem layer applies.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GrantOrigin {
    /// Implicit workspace access.
    Mode,
    /// Protected workspace metadata.
    Protected,
    /// Deployment rule.
    Entry,
    /// Requested limitation.
    Restriction,
    /// Approved escalation.
    Approval,
}

/// An effective layer of filesystem access.
#[derive(Serialize, Deserialize)]
pub struct GrantLayer {
    /// Normalized path and access.
    #[serde(flatten)]
    pub entry: FileSystemEntry,
    /// Source of the rule.
    pub origin: GrantOrigin,
}

/// Writable root paths and exceptions to broad grants.
#[derive(Serialize)]
pub struct WritableRoots<'a> {
    /// Writable directories.
    pub roots: Vec<&'a str>,
    /// Read-only and denied exceptions.
    pub denied: Vec<&'a str>,
}

/// Ordered grants with protected subpaths and restrictions applied.
pub struct Grants {
    raw: Vec<grants::Layer>,
    layers: Vec<GrantLayer>,
    baseline: Value,
}
impl Grants {
    /// Effective grants in application order.
    pub fn layers(&self) -> &[GrantLayer] {
        &self.layers
    }
    /// Effective lexical access. Resolve symlinks before using this for a filesystem decision.
    pub fn access(&self, path: &str) -> FileSystemAccess {
        let access = grants::access(path, self.raw.iter().map(|layer| &layer.entry), &self.baseline);
        serde_json::from_value(access.clone()).unwrap_or(FileSystemAccess::Deny)
    }
    /// Writable root directories and exceptions.
    pub fn writable_roots(&self) -> WritableRoots<'_> {
        WritableRoots {
            roots: grants::writable(&self.raw),
            denied: grants::paths_where(&self.raw, |value| value != "write"),
        }
    }
    /// All paths with access denied.
    pub fn unreadable_paths(&self) -> Vec<&str> {
        grants::paths_where(&self.raw, |value| value == "deny")
    }
}
