//! Catalog shape, model identity and bounds for all registry readers.
use super::{ProviderInfo, RegistryError};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub(crate) const DEFAULT_MODELS: u32 = 2_048;
pub(crate) const DEFAULT_BYTES: u32 = 4_194_304;
/// Uncached adapter generations have no stable cache revision.
pub const UNCACHED: &str = "adapter-uncached";

/// Default freshness for an uncached generation, shared with the adapter binding.
pub fn generation_state(empty: bool) -> CatalogState {
    if empty {
        CatalogState::Empty
    } else {
        CatalogState::Fresh
    }
}

/// Requested freshness of one registry lookup.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Refresh {
    /// Use the provider's normal freshness policy.
    #[default]
    IfStale,
    /// Request a new generation.
    Force,
}

/// Provider observation for a model catalog.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogState {
    /// Declared by the application.
    Static,
    /// Observation returned usable models.
    Fresh,
    /// A successful observation returned no models.
    Empty,
    /// Retained from an older generation.
    Stale,
    /// No observation available.
    Unavailable,
}

impl CatalogState {
    /// Stable wire spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Fresh => "fresh",
            Self::Empty => "empty",
            Self::Stale => "stale",
            Self::Unavailable => "unavailable",
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn ordinal(value: Option<&str>) -> u32 {
        for (state, position) in [
            (Self::Static, 1),
            (Self::Fresh, 2),
            (Self::Empty, 3),
            (Self::Stale, 4),
            (Self::Unavailable, 5),
        ] {
            if value == Some(state.name()) {
                return position;
            }
        }
        0
    }
}

/// Registry admission budgets for one model list.
#[derive(Clone, Copy)]
pub struct CatalogLimits {
    /// Maximum number of rows. Defaults to 2,048.
    pub models: u32,
    /// Maximum UTF-8 bytes in the serialized model list. Defaults to 4 MiB.
    pub bytes: u32,
}

impl Default for CatalogLimits {
    fn default() -> Self {
        Self {
            models: DEFAULT_MODELS,
            bytes: DEFAULT_BYTES,
        }
    }
}

pub(crate) enum CatalogFact {
    Array,
    RowsExceeded,
    BytesExceeded,
}

pub(crate) enum EntryFact {
    Owner,
    Id,
    Label,
    Seen,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Violation {
    Shape,
    Size,
    Identity,
    Duplicate,
}

impl Violation {
    pub(crate) fn status(self) -> u32 {
        match self {
            Self::Shape | Self::Identity => 1,
            Self::Size | Self::Duplicate => 2,
        }
    }

    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Self::Shape => "\" returned a catalog that is not an array",
            Self::Size => "\" catalog exceeds the configured registry limit",
            Self::Identity => "\" advertised a model entry with invalid identity",
            Self::Duplicate => "\" advertised model \"",
        }
    }

    pub(crate) const DUPLICATE_END: &'static str = "\" more than once";

    fn fault(self, provider: &str, model: Option<&str>) -> RegistryError {
        let mut message = format!("route \"{provider}{}", self.suffix());
        if self == Self::Duplicate
            && let Some(model) = model
        {
            message.push_str(model);
            message.push_str(Self::DUPLICATE_END);
        }
        RegistryError::new("INVALID_CATALOG", message)
    }
}

pub(crate) fn extent<E>(mut read: impl FnMut(CatalogFact) -> Result<bool, E>) -> Result<Option<Violation>, E> {
    use CatalogFact::{Array, BytesExceeded, RowsExceeded};
    if !read(Array)? {
        return Ok(Some(Violation::Shape));
    }
    Ok((read(RowsExceeded)? || read(BytesExceeded)?).then_some(Violation::Size))
}

pub(crate) fn entry<E>(mut read: impl FnMut(EntryFact) -> Result<bool, E>) -> Result<Option<Violation>, E> {
    use EntryFact::{Id, Label, Owner, Seen};
    if !read(Owner)? || !read(Id)? || !read(Label)? {
        return Ok(Some(Violation::Identity));
    }
    Ok(read(Seen)?.then_some(Violation::Duplicate))
}

impl CatalogLimits {
    /// Both limits must be positive integers.
    pub fn validate(self) -> Result<(), RegistryError> {
        for (name, limit) in [("maxCatalogModels", self.models), ("maxCatalogBytes", self.bytes)] {
            if let Err(error) = crate::runtime::registry::positive(&serde_json::json!(limit), name) {
                let message = error
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                return Err(RegistryError::new("INVALID_CATALOG", message));
            }
        }
        Ok(())
    }

    /// Check size before any row identity checks, preserving provider order.
    pub fn check(&self, provider: &str, rows: &[ModelInfo]) -> Result<(), RegistryError> {
        if let Some(failure) = extent(|fact| {
            Ok::<_, RegistryError>(match fact {
                CatalogFact::Array => true,
                CatalogFact::RowsExceeded => rows.len() > usize::try_from(self.models).unwrap_or(usize::MAX),
                CatalogFact::BytesExceeded => {
                    let bytes = serde_json::to_vec(rows).map_err(|_| Violation::Size.fault(provider, None))?;
                    bytes.len() > usize::try_from(self.bytes).unwrap_or(usize::MAX)
                }
            })
        })? {
            return Err(failure.fault(provider, None));
        }
        let mut seen = HashSet::new();
        for row in rows {
            if let Some(failure) = entry(|fact| {
                Ok::<_, RegistryError>(match fact {
                    EntryFact::Owner => row.provider == provider,
                    EntryFact::Id => !row.id.is_empty(),
                    EntryFact::Label => !row.name.is_empty(),
                    EntryFact::Seen => !seen.insert(&row.id),
                })
            })? {
                return Err(failure.fault(provider, Some(&row.id)));
            }
        }
        Ok(())
    }
}

/// Observed models, in the order supplied by an adapter.
pub struct CatalogSnapshot {
    /// Model provider at the start of this lookup.
    pub provider: ProviderInfo,
    /// Freshness of the observation.
    pub state: CatalogState,
    /// Revision of the catalog.
    pub revision: String,
    /// Validated models.
    pub models: Vec<ModelInfo>,
    /// Time of this observation.
    pub observed_at: std::time::SystemTime,
}

impl CatalogSnapshot {
    /// Build a validated, uncached generation.
    pub fn uncached(
        provider: ProviderInfo,
        models: Vec<ModelInfo>,
        at: std::time::SystemTime,
        limits: CatalogLimits,
    ) -> Result<Self, RegistryError> {
        limits.check(&provider.id, &models)?;
        Ok(Self {
            provider,
            state: generation_state(models.is_empty()),
            revision: UNCACHED.into(),
            models,
            observed_at: at,
        })
    }
}

/// Public entry for a model selector.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ModelInfo {
    /// Name of the provider.
    pub provider: String,
    /// Wire model identifier.
    pub id: String,
    /// Label, falling back to the model identifier.
    pub name: String,
    /// Optional detail for similar variants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
