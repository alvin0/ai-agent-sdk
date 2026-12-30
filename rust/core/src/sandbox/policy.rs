use serde_json::{Value, json};

use super::{
    grants::{self, Entry},
    path::{self, Collator},
};

/// Deployment and session filesystem authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxMode {
    /// No implicit writable workspace.
    ReadOnly,
    /// Permit writes to the workspace except protected subpaths.
    WorkspaceWrite,
    /// Disable process confinement.
    DangerFullAccess,
}

impl SandboxMode {
    pub(super) const fn token(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::WorkspaceWrite => "workspace-write",
            Self::DangerFullAccess => "danger-full-access",
        }
    }

    const fn rank(self) -> i32 {
        match self {
            Self::ReadOnly => 0,
            Self::WorkspaceWrite => 1,
            Self::DangerFullAccess => 2,
        }
    }
}

pub const MODES: &[&str] = &[
    SandboxMode::ReadOnly.token(),
    SandboxMode::WorkspaceWrite.token(),
    SandboxMode::DangerFullAccess.token(),
];

pub fn mode_rank(value: &str) -> i32 {
    [
        SandboxMode::ReadOnly,
        SandboxMode::WorkspaceWrite,
        SandboxMode::DangerFullAccess,
    ]
    .into_iter()
    .find(|mode| mode.token() == value)
    .map_or(-1, SandboxMode::rank)
}
pub const NETWORK: &[&str] = &["deny", "loopback", "allow-all"];

const FORGED: &str = concat!(
    "Sandbox escalation requires an approval minted by approveSandboxEscalation(); ",
    "a plain object cannot widen a policy, because a tool payload can contain one",
);
const EXPIRED: &str = concat!(
    "This sandbox approval has expired; an escalation outliving the moment it was ",
    "granted is an escalation nobody is still watching",
);
const SPENT: &str =
    "This sandbox approval was already used; a grant given for one operation cannot be replayed for the next";

pub struct Approval<'a> {
    pub expires: Option<f64>,
    pub spent: bool,
    pub scope: Option<&'a str>,
}

pub fn approval(token: Option<Approval<'_>>, now: Option<f64>) -> Result<bool, String> {
    let Some(token) = token else {
        return Err(FORGED.into());
    };
    if matches!((token.expires, now), (Some(expires), Some(now)) if now > expires) {
        return Err(EXPIRED.into());
    }
    if token.spent {
        return Err(SPENT.into());
    }
    Ok(token.scope.unwrap_or("single-call") == "single-call")
}

pub fn rank(values: &[&str], value: &Value) -> i32 {
    values
        .iter()
        .zip(0..)
        .find_map(|(&mode, index)| (value == mode).then_some(index))
        .unwrap_or(-1)
}

pub fn confined(mode: &Value) -> bool {
    mode != "danger-full-access"
}

fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(fields) => fields
            .get("invalidMode")
            .and_then(Value::as_str)
            .unwrap_or("[object Object]")
            .to_owned(),
        Value::Array(items) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { display(item) })
            .collect::<Vec<_>>()
            .join(","),
        _ => value.to_string(),
    }
}

pub fn requested_network(ceiling: &Value, requested: Option<&Value>) -> Result<bool, String> {
    let Some(requested) = requested else { return Ok(false) };
    let requested_rank = rank(NETWORK, requested);
    if requested_rank < 0 {
        return Err(format!("Unknown network mode '{}'", display(requested)));
    }
    Ok(requested_rank < rank(NETWORK, ceiling))
}

pub fn narrow_network(ceiling: &Value, requested: Option<&Value>) -> Result<Value, String> {
    Ok(if requested_network(ceiling, requested)? {
        requested.unwrap_or(ceiling)
    } else {
        ceiling
    }
    .clone())
}

fn present(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

fn requested_mode<'a>(request: &'a Value, defaults: &'a Value) -> Result<&'a Value, String> {
    let ceiling = present(request.get("sessionMode"))
        .or_else(|| defaults.get("mode"))
        .ok_or("Unknown sandbox mode 'undefined'")?;
    let ceiling_rank = rank(MODES, ceiling);
    if ceiling_rank < 0 {
        return Err(format!("Unknown sandbox mode '{}'", display(ceiling)));
    }
    if let Some(requested) = request.get("mode") {
        let requested_rank = rank(MODES, requested);
        if requested_rank < 0 {
            return Err(format!("Unknown sandbox mode '{}'", display(requested)));
        }
        if requested_rank < ceiling_rank {
            return Ok(requested);
        }
    }
    Ok(ceiling)
}

fn entries(value: Option<&Value>) -> Result<Vec<Entry>, String> {
    present(value).map_or_else(
        || Ok(vec![]),
        |value| serde_json::from_value(value.clone()).map_err(|error| error.to_string()),
    )
}

pub fn resolve(
    request: &Value,
    defaults: &Value,
    approved: Option<&Value>,
    compare: &mut Collator<'_>,
) -> Result<Value, String> {
    if approved.is_none() && request.get("approval").is_some() {
        return Err(FORGED.into());
    }
    let narrowed = requested_mode(request, defaults)?;
    let mode = approved
        .and_then(|grant| present(grant.get("mode")))
        .unwrap_or(narrowed);
    let workspace = present(request.get("cwd"))
        .or_else(|| defaults.get("workspaceRoot"))
        .and_then(Value::as_str)
        .ok_or("Sandbox workspace root must be a string")?;
    let workspace = path::normalize(workspace);
    if !path::absolute(&workspace) {
        return Err(format!(
            "Sandbox workspace root must be absolute, received '{workspace}'"
        ));
    }
    let restrictions = entries(request.get("entries"))?;
    if let Some(entry) = restrictions.iter().find(|entry| entry.access == "write") {
        return Err(format!(
            concat!(
                "A requested entry may not grant write access to '{}'; ",
                "widening a policy requires an approval minted by approveSandboxEscalation()",
            ),
            entry.path
        ));
    }
    let grants = [
        ("entries", grants::order(entries(defaults.get("entries"))?, compare)),
        ("restrictions", grants::order(restrictions, compare)),
        (
            "approvedEntries",
            grants::order(entries(approved.and_then(|grant| grant.get("entries")))?, compare),
        ),
    ];
    let network = if let Some(network) = approved.and_then(|grant| present(grant.get("network"))) {
        network.clone()
    } else {
        narrow_network(
            present(defaults.get("network")).unwrap_or(&json!("allow-all")),
            request.get("network"),
        )?
    };
    let mut fields = serde_json::Map::new();
    fields.insert("mode".into(), mode.clone());
    fields.insert("workspaceRoot".into(), json!(workspace));
    fields.insert("network".into(), network);
    if let Some(value) = defaults.get("baseline") {
        fields.insert("baseline".into(), value.clone());
    }
    for (name, entries) in grants {
        if !entries.is_empty() {
            fields.insert(name.into(), json!(entries));
        }
    }
    if let Some(value) = request.get("sessionId") {
        fields.insert("sessionId".into(), value.clone());
    }
    Ok(Value::Object(fields))
}

/// Compile every unapproved mode/network choice for one scalar deployment.
/// Rows include the omitted choice. Unknown values still use normal validation.
pub fn choices(defaults: &Value, input: &Value, compare: &mut Collator<'_>) -> Result<Value, String> {
    // Preserve failure precedence for unknown selectors and invalid defaults.
    resolve(input, defaults, None, compare)?;
    let mut rows = Vec::with_capacity((MODES.len() + 1) * (NETWORK.len() + 1));
    for mode in std::iter::once(None).chain(MODES.iter().copied().map(Some)) {
        for network in std::iter::once(None).chain(NETWORK.iter().copied().map(Some)) {
            let mut request = serde_json::Map::new();
            if let Some(mode) = mode {
                request.insert("mode".into(), json!(mode));
            }
            if let Some(network) = network {
                request.insert("network".into(), json!(network));
            }
            let value = resolve(&Value::Object(request), defaults, None, compare)?;
            rows.push(json!([mode, network, value]));
        }
    }
    Ok(Value::Array(rows))
}

// A one-off, unapproved scalar request need not build the whole decision
// table. The host sends indexes into the two Rust-published vocabularies.
// -2 means omitted, -1 means invalid. Return zero to use the general resolver
// for normalization, unknown values and exact error ordering.
pub fn scalar_choice(root: &str, selectors: i32) -> u32 {
    let [mode, network, ask_mode, ask_network] =
        selectors.to_le_bytes().map(|byte| i32::from(i8::from_ne_bytes([byte])));
    if !path::canonical_posix(root) {
        return 0;
    }
    fn narrow(n: usize, ceiling: i32, requested: i32) -> Option<usize> {
        let ceiling = usize::try_from(ceiling).ok().filter(|&rank| rank < n)?;
        if requested == -2 {
            return Some(ceiling);
        }
        let requested = usize::try_from(requested).ok().filter(|&rank| rank < n)?;
        Some(ceiling.min(requested))
    }
    let network = if network == -2 { 2 } else { network };
    let Some(mode) = narrow(MODES.len(), mode, ask_mode) else {
        return 0;
    };
    let Some(network) = narrow(NETWORK.len(), network, ask_network) else {
        return 0;
    };
    u32::try_from(1 + mode * NETWORK.len() + network).unwrap_or_default()
}

pub fn scalar_shapes() -> Value {
    let pairs = MODES
        .iter()
        .flat_map(|mode| NETWORK.iter().map(move |network| json!([mode, network])));
    Value::Array(std::iter::once(Value::Null).chain(pairs).collect())
}
