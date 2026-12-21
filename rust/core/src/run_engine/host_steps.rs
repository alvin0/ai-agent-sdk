//! Session state fields and their last users. The host no longer interprets
//! a second generated instruction stream to execute a single Rust effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    Unregister,
    ReleaseEffects,
    ReleaseActive,
    FreeSession,
}
use Capability::*;

pub fn checkpoint_result([expired, failed, teardown]: [bool; 3]) -> &'static str {
    match (expired, failed, teardown) {
        (_, true, true) => "fatal",
        (_, true, false) => "reject",
        (true, false, _) => "deadline",
        _ => "save",
    }
}

/// Optional handles expire at the cleanup edge, including on the failure path.
/// Do not release state needed by detached history, memory or team views here.
pub const LEASE_ENDS: &[(Capability, &[&str])] = &[
    (Unregister, &["tracking"]),
    (ReleaseEffects, &["lifecycleRun"]),
    (ReleaseActive, &["active"]),
    (
        FreeSession,
        &[
            "bound",
            "forcedSystem",
            "managedConfiguration",
            "openObserved",
            "toolSlots",
            "instructions",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retained_views_survive_shutdown() {
        let mut expired = std::collections::BTreeSet::new();
        for (_, fields) in LEASE_ENDS {
            for field in *fields {
                assert!(expired.insert(*field));
            }
        }
        for retained in ["checkpoint", "history", "memory", "outcome"] {
            assert!(!expired.contains(retained));
        }
    }
}
