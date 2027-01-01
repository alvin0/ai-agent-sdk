//! Authority of a provider's discovery record over a loaded body.
use super::{
    definition_constants::MAX_SKILL_RESOURCE_CHARS,
    flow::Kind,
    provider::SkillCatalogError,
    sdk::{Skill, SkillError, SkillSummary},
};

pub(crate) fn identity(kind: Kind, provider: &str, expected: &str, actual: &str) -> Result<(), SkillCatalogError> {
    if expected == actual {
        return Ok(());
    }
    match kind {
        Kind::Plugin => Err(SkillCatalogError::UnavailableReference),
        _ => Err(SkillError(format!(
            "skill provider '{provider}' loaded '{actual}' for candidate '{expected}'"
        ))
        .into()),
    }
}

mod authority;
pub(crate) use authority::{Listing, advertised};

pub(super) fn resolve(mut skill: Skill, row: &SkillSummary, kind: Kind) -> Result<Skill, SkillCatalogError> {
    let listed = &mut skill.summary;
    let original = listed.id.clone();

    let fields = Listing {
        id: row.id.clone(),
        source: row.source.clone(),
        provider: row.provider.clone(),
        invocation: row.invocation,
    }
    .overlay(kind, listed.resource_base.take(), row.resource_base.clone());
    if let Some(id) = fields.id {
        listed.id = id
    }
    listed.resource_base = fields.base;
    listed.source = fields.source;
    listed.provider = fields.provider;
    listed.invocation = fields.invocation;
    skill.validate()?;
    identity(kind, &row.provider, &row.id, &original)?;
    Ok(skill)
}

pub(crate) fn resource_limit(count: f64) -> bool {
    count > f64::from(u32::try_from(MAX_SKILL_RESOURCE_CHARS).unwrap_or(u32::MAX))
}

pub(crate) fn resource_error(path: &str) -> String {
    format!("skill resource '{path}' exceeds {MAX_SKILL_RESOURCE_CHARS} characters")
}

pub(super) fn resource(path: &str, text: &str) -> Result<(), SkillError> {
    let count = u32::try_from(text.encode_utf16().count()).map_or(f64::INFINITY, f64::from);
    if resource_limit(count) {
        return Err(SkillError(resource_error(path)));
    }
    Ok(())
}

/// A reference is owned only by a versioned provider. Legacy providers
/// with a matching label cannot claim persisted locators.
pub(crate) fn find_owner<T, E>(
    provider: &str,
    sources: impl IntoIterator<Item = Result<(T, Option<String>), E>>,
) -> Result<Option<T>, E> {
    for source in sources {
        let (item, plugin) = source?;
        if plugin.as_deref() == Some(provider) {
            return Ok(Some(item));
        }
    }
    Ok(None)
}

/// Preserve catalog order and omit activations with no current listing.
pub(crate) fn active_summaries<T, E>(rows: impl IntoIterator<Item = Result<(T, bool), E>>) -> Result<Vec<T>, E> {
    let mut active = Vec::new();
    for row in rows {
        let (summary, present) = row?;
        if present {
            active.push(summary)
        }
    }
    Ok(active)
}
