//! Namespace order and skill control reservations at a runtime boundary.
use std::{collections::HashMap, fmt};
pub(crate) const CONFLICT_MESSAGE: &str = "Capability identity conflicts in this scope";
pub(crate) const TOOL_CONFLICT: &str = "TOOL_NAME_CONFLICT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Tool,
    Skill,
    Provider,
}

impl Scope {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Tool => TOOL_CONFLICT,
            Self::Skill => "SKILL_ID_CONFLICT",
            Self::Provider => "SKILL_PROVIDER_ID_CONFLICT",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Tool => "tool-name",
            Self::Skill => "skill-id",
            Self::Provider => "skill-provider-id",
        }
    }
}

/// A duplicate in one executable namespace. The name itself is never retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilityIdentityConflict {
    scope: Scope,
    first: usize,
    second: usize,
}

impl CapabilityIdentityConflict {
    /// Stable SDK error code for this namespace.
    pub fn code(self) -> &'static str {
        self.scope.code()
    }
    /// Namespace checked independently of all others.
    pub fn namespace(self) -> &'static str {
        self.scope.name()
    }
    /// Display key, always redacted.
    pub fn key(self) -> &'static str {
        crate::leaf::error_codes::REDACTED_IDENTITY_KEY
    }
    /// Zero-based position of the original declaration within this namespace.
    pub fn first_index(self) -> usize {
        self.first
    }
    /// Zero-based position of the repeat within this namespace.
    pub fn second_index(self) -> usize {
        self.second
    }
}
impl fmt::Display for CapabilityIdentityConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(CONFLICT_MESSAGE)
    }
}
impl std::error::Error for CapabilityIdentityConflict {}

pub(crate) fn enabled<N: PartialOrd + From<u8>, E>(
    allowed: Option<N>,
    sources: impl FnOnce() -> Result<N, E>,
    permitted: impl FnOnce() -> Result<N, E>,
) -> Result<bool, E> {
    Ok(allowed != Some(N::from(0)) && super::inherit::reserves_skills(sources()?, permitted)?)
}

/// Preserve lazy skill reads. A tool conflict is raised before inspecting individual skill sources.
pub(crate) fn validate<T, E>(
    [mut tools, native, extra]: [Vec<T>; 3],
    reserved: impl Iterator<Item = T>,
    mut ids: impl FnMut(Scope) -> Result<Vec<T>, E>,
    mut check: impl FnMut(Scope, Vec<T>) -> Result<(), E>,
) -> Result<(), E> {
    tools.extend(native);
    tools.extend(extra);
    tools.extend(reserved);
    check(Scope::Tool, tools)?;
    for scope in [Scope::Skill, Scope::Provider] {
        check(scope, ids(scope)?)?;
    }
    Ok(())
}

pub(crate) fn reservations<'a>(enabled: bool) -> impl Iterator<Item = &'a str> {
    let names: &'a [&'a str] = &crate::skill::tool_names::SKILL_TOOL_NAMES;
    names.iter().copied().filter(move |_| enabled)
}

pub(crate) fn unique(scope: Scope, names: Vec<&str>) -> Result<(), CapabilityIdentityConflict> {
    let mut seen = HashMap::with_capacity(names.len());
    let conflict =
        crate::leaf::errors::first_repeat(
            names.into_iter().enumerate(),
            |name, index| Ok(seen.insert(name, index)),
        )?;
    match conflict {
        Some((first, second)) => Err(CapabilityIdentityConflict { scope, first, second }),
        None => Ok(()),
    }
}
