//! Platform runner metadata and probe ordering.

use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub use super::runner_facts::{CHAINS, MINIMUM_SAFE_VERSION, RUNNERS};

/// An attempted runner command.
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Probe {
    Version,
    Bubblewrap { restricted: bool },
    Seatbelt,
}

/// Exit facts from a host process.
pub struct Exit {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Confirm the version before attempting to apply the real confinement profile.
pub fn probe<E>(id: &str, mut execute: impl FnMut(Probe) -> Result<Exit, E>) -> Result<bool, E> {
    if id == "seatbelt" {
        return Ok(execute(Probe::Seatbelt)?.success);
    }
    let version = execute(Probe::Version)?;
    if !version.success || !super::bwrap_version(&format!("{}\n{}", version.stdout, version.stderr)) {
        return Ok(false);
    }
    Ok(execute(Probe::Bubblewrap {
        restricted: RUNNERS
            .iter()
            .find(|runner| runner.id == id)
            .is_none_or(|runner| runner.restricted),
    })?
    .success)
}

impl Probe {
    /// Effect name as presented to a synchronous host.
    pub fn capability(self) -> &'static str {
        match self {
            Self::Version => "runnerVersion",
            Self::Bubblewrap { .. } => "runnerBubblewrap",
            Self::Seatbelt => "runnerSeatbelt",
        }
    }
}

/// Run the probe through the synchronous effect bridge.
pub fn with_effects(id: &str, host: &mut Effect<'_>) -> Result<Value, Fault> {
    probe(id, |operation| {
        let payload = json!(matches!(operation, Probe::Bubblewrap { restricted: true }));
        let result = host(operation.capability(), payload)?;
        let field = |key| result.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        Ok(Exit {
            success: result.get("success") == Some(&Value::Bool(true)),
            stdout: field("stdout"),
            stderr: field("stderr"),
        })
    })
    .map(Value::Bool)
}
