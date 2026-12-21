use super::{WINDOWS_UNAVAILABLE_REASON, bwrap, runner_facts, seatbelt};
use serde_json::{Value, json};

/// Diagnose runner availability using the host's existing functional probes.
pub fn diagnose<E>(platform: &str, mut probe: impl FnMut(&str) -> Result<bool, E>) -> Result<Value, E> {
    let chain = runner_facts::CHAINS
        .iter()
        .find_map(|(name, chain)| (*name == platform).then_some(*chain))
        .unwrap_or_default();
    let mut errors = Vec::new();
    for &candidate in chain {
        if probe(candidate)? {
            let enforcement = runner_facts::RUNNERS
                .iter()
                .find_map(|runner| (runner.id == candidate).then_some(runner.enforcement))
                .unwrap_or_default();
            let warnings = if enforcement == "full" {
                vec![]
            } else {
                vec![format!(
                    "{candidate} enforces only part of the promised file effects on this host"
                )]
            };
            return Ok(json!({
                "platform": platform, "backend": candidate, "enforcement": enforcement,
                "errors": [], "warnings": warnings, "fenceAvailable": true
            }));
        }
        errors.push(remediation(candidate));
    }
    if chain.is_empty() {
        errors.push(if platform == "win32" {
            WINDOWS_UNAVAILABLE_REASON.to_owned()
        } else {
            format!("platform {platform} has no process-confinement backend in this package")
        });
    }
    Ok(json!({ "platform": platform, "errors": errors, "warnings": [], "fenceAvailable": true }))
}

fn remediation(candidate: &str) -> String {
    let (program, hint) = match candidate {
        "bwrap" => (
            bwrap::PROGRAM,
            "install bubblewrap >= 0.12.0, or run under WSL2 rather than WSL1",
        ),
        "bwrap-restricted" => (
            bwrap::PROGRAM,
            concat!(
                "install bubblewrap >= 0.12.0; it must also be able to create user namespaces (WSL1 cannot), ",
                "and a container host must permit unprivileged user namespaces",
            ),
        ),
        _ => (
            seatbelt::PROGRAM,
            "sandbox-exec is missing from /usr/bin, which means this is not a supported macOS host",
        ),
    };
    format!("{program} is unusable: {hint}")
}
