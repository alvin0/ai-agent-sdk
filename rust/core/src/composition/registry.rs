//! Atomic adapter route exchanges. The binding records each route before calling
//! provider code, so reentry cannot change the facts already observed.
use crate::registry_topology::RegistryAdapterSlots;
use crate::runtime::policy::{Route, registration_route};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// A registration rejection with a stable SDK error code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryError {
    /// Machine-readable SDK error code.
    pub code: &'static str,
    /// Diagnostic including the conflicting route when present.
    pub message: String,
}
impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for RegistryError {}

impl RegistryError {
    /// Diagnostic for an absent registry route.
    pub fn missing(provider: &str) -> Self {
        Self::new(
            "NO_ADAPTER",
            format!("no adapter registered for provider route \"{provider}\""),
        )
    }

    /// Provider-supplied discovery failure.
    pub fn discovery(message: impl Into<String>) -> Self {
        Self::new("INVALID_CATALOG", message)
    }

    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Reject an initial registration with no aliases. Replacements may remove every alias.
    pub fn initial(empty: bool) -> Result<(), Self> {
        if empty {
            return Err(Self::new(
                "INVALID_ADAPTER",
                "an adapter must register at least one provider route",
            ));
        }
        Ok(())
    }

    /// Replacement after disposal is invalid. Repeated disposal is harmless.
    pub fn disposed() -> Self {
        Self::new(
            "REGISTRATION_DISPOSED",
            "a disposed adapter registration cannot replace its routes",
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) enum RouteFacts {
    Empty,
    Free,
    Repeated,
    Occupied,
    Owned,
}

const NONEMPTY: u8 = 1;
const REPEATED: u8 = 2;
const OCCUPIED: u8 = 4;
const OWNED: u8 = 8;
const METADATA: u8 = 16;

impl RouteFacts {
    pub(crate) fn encode(self, metadata: bool) -> u8 {
        let bits = match self {
            Self::Empty => 0,
            Self::Free => NONEMPTY,
            Self::Repeated => NONEMPTY | REPEATED,
            Self::Occupied => NONEMPTY | OCCUPIED,
            Self::Owned => NONEMPTY | OCCUPIED | OWNED,
        };
        if metadata { bits | METADATA } else { bits }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn admitted(self) -> bool {
        rejection(self.encode(true)).is_none()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Invalid {
    Name,
    Conflict,
    Metadata,
}

impl Invalid {
    pub(crate) fn status(self) -> u32 {
        match self {
            Self::Name => 1,
            Self::Conflict => 2,
            Self::Metadata => 3,
        }
    }

    pub(crate) fn terms(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Name => (
                "INVALID_ADAPTER",
                "adapter provider route names must be non-empty strings",
                "",
            ),
            Self::Conflict => (
                "DUPLICATE_ADAPTER",
                "an adapter for provider route \"",
                "\" is already registered",
            ),
            Self::Metadata => (
                "INVALID_ADAPTER",
                "adapter metadata for route \"",
                "\" must preserve its id and carry a non-empty name",
            ),
        }
    }

    fn error(self, name: &str) -> RegistryError {
        let (code, start, end) = self.terms();
        let message = if end.is_empty() {
            start.to_owned()
        } else {
            format!("{start}{name}{end}")
        };
        RegistryError::new(code, message)
    }
}

pub(crate) fn rejection(bits: u8) -> Option<Invalid> {
    match registration_route(
        bits & NONEMPTY != 0,
        bits & REPEATED != 0,
        bits & OCCUPIED != 0 && bits & OWNED == 0,
    ) {
        Route::Invalid => Some(Invalid::Name),
        Route::Duplicate => Some(Invalid::Conflict),
        Route::Vacant => (bits & METADATA == 0).then_some(Invalid::Metadata),
    }
}

/// Published route with its provider display name.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ProviderInfo {
    /// The name callers use to select this provider.
    pub id: String,
    /// Display name. Defaults to the route.
    pub name: String,
}

impl From<String> for ProviderInfo {
    fn from(id: String) -> Self {
        Self { name: id.clone(), id }
    }
}

impl From<&str> for ProviderInfo {
    fn from(id: &str) -> Self {
        id.to_owned().into()
    }
}

/// Ordered provider slots and metadata. An adapter's aliases are changed together.
#[derive(Default)]
pub struct Directory {
    slots: RegistryAdapterSlots,
    info: HashMap<u32, ProviderInfo>,
}

/// Handles added and removed by a committed adapter exchange.
pub struct Changes {
    /// Retired host slots, to be released after the exchange.
    pub removed: Vec<u32>,
    /// New host slots in supplied route order.
    pub installed: Vec<u32>,
}

impl Directory {
    /// Resolve a currently installed provider.
    pub fn slot(&self, route: &str) -> Option<u32> {
        let slot = self.slots.get(route);
        (slot != 0).then_some(slot)
    }

    /// Metadata captured for one current registration.
    pub fn info(&self, slot: u32) -> Option<&ProviderInfo> {
        self.info.get(&slot)
    }

    /// Providers in publication order.
    pub fn providers(&self) -> impl Iterator<Item = &ProviderInfo> {
        self.slots.ordered().filter_map(|slot| self.info.get(&slot))
    }

    /// Validate every proposed alias against the current registrations.
    pub fn validate(&self, owned: &[u32], incoming: &[ProviderInfo]) -> Result<(), RegistryError> {
        let mut names = HashSet::new();
        for entry in incoming {
            let previous = self.slots.get(&entry.id);
            let facts = if entry.id.is_empty() {
                RouteFacts::Empty
            } else if !names.insert(&entry.id) {
                RouteFacts::Repeated
            } else if previous == 0 {
                RouteFacts::Free
            } else if owned.contains(&previous) {
                RouteFacts::Owned
            } else {
                RouteFacts::Occupied
            };
            if let Some(invalid) = rejection(facts.encode(!entry.name.is_empty())) {
                return Err(invalid.error(&entry.id));
            }
        }
        Ok(())
    }

    /// Atomically validate and replace the caller's live aliases.
    pub fn replace(&mut self, owned: &[u32], incoming: Vec<ProviderInfo>) -> Result<Changes, RegistryError> {
        self.validate(owned, &incoming)?;
        let outgoing = owned
            .iter()
            .filter_map(|slot| self.info.get(slot).map(|info| info.id.clone()))
            .collect();
        let names = incoming.iter().map(|entry| entry.id.clone()).collect();
        let (removed, rows) = self
            .slots
            .publish(outgoing, names)
            .ok_or_else(|| RegistryError::new("INVALID_ADAPTER", RegistryAdapterSlots::SLOTS_EXHAUSTED))?;
        let installed = rows.into_iter().map(|[id, _]| id).collect::<Vec<_>>();
        for id in &removed {
            self.info.remove(id);
        }
        self.info.extend(installed.iter().copied().zip(incoming));
        Ok(Changes { removed, installed })
    }
}

pub mod catalog;
pub mod installation;
pub mod metadata;
pub mod normalize;
