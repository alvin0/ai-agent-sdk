//! Inheritance for agent definitions. Select a replacement before reading the source.
use super::definition::COMPACTION_FIELDS;

pub(crate) fn field<T>(replacement: Option<T>, source: impl FnOnce() -> T) -> T {
    replacement.unwrap_or_else(source)
}

/// The compaction policy selected when a session is initialized or reset.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CompactionSource {
    /// Use the session override.
    Session,
    /// Inherit the definition.
    Definition,
    /// No compactor is needed.
    Disabled,
}

pub(crate) fn compaction_source(replacement: Option<bool>, inherited: bool) -> CompactionSource {
    match replacement {
        Some(true) => CompactionSource::Session,
        None if inherited => CompactionSource::Definition,
        _ => CompactionSource::Disabled,
    }
}

/// A replacement, a disabled policy, or the selected fields of an inherited policy.
pub enum Summary<T> {
    /// Caller-supplied replacement, including an explicit disable.
    Replace(T),
    /// The source definition explicitly turned compaction off.
    Disabled,
    /// Enabled source with its present option values in capture order.
    Inherit(Vec<(&'static str, T)>),
}

/// Select the compaction input of a derived definition. A replacement bypasses source inspection.
pub fn compaction<T, E>(
    replacement: Option<T>,
    disabled: impl FnOnce() -> Result<bool, E>,
    mut read: impl FnMut(&str) -> Result<Option<T>, E>,
) -> Result<Summary<T>, E> {
    let enabled = replacement.is_none() && !disabled()?;
    match compaction_source(replacement.as_ref().map(|_| true), enabled) {
        CompactionSource::Session => Ok(replacement.map_or(Summary::Disabled, Summary::Replace)),
        CompactionSource::Disabled => Ok(Summary::Disabled),
        CompactionSource::Definition => {
            let mut values = Vec::new();
            for &key in COMPACTION_FIELDS {
                if let Some(value) = read(key)? {
                    values.push((key, value));
                }
            }
            Ok(Summary::Inherit(values))
        }
    }
}

/// Reserve the built-in skill tool names for any nonempty definition-level list.
pub(crate) fn reserves_skills<N: PartialOrd + From<u8>, E>(
    sources: N,
    ids: impl FnOnce() -> Result<N, E>,
) -> Result<bool, E> {
    Ok(sources > N::from(0) || ids()? > N::from(0))
}

/// Preserve the observable order of presence, finiteness and conversion.
pub fn timeout<T, E>(
    missing: bool,
    constructor: impl FnOnce() -> Result<T, E>,
    finite: impl FnOnce(&T) -> Result<bool, E>,
    number: impl FnOnce(&T) -> Result<Option<f64>, E>,
) -> Result<bool, E> {
    if missing {
        return Ok(true);
    }
    let value = constructor()?;
    Ok(finite(&value)? && number(&value)?.is_some_and(crate::tool::definition::positive_timeout))
}
