//! Managed team features a host can probe before relying on them.

/// `MANAGED_TEAM_FEATURES`: each feature and whether this build provides it.
pub const MANAGED_TEAM_FEATURES: &[(&str, bool)] = &[("collaboration", true)];
