//! Context registrations are replaced in their original positions. New ids follow in session order.
use std::collections::{HashMap, HashSet};

/// Return the slots selected by the session after applying its overrides to the agent defaults.
/// With no overrides, registration order is unchanged.
pub fn select<'a, T: Copy>(
    base: impl IntoIterator<Item = (&'a str, T)>,
    session: impl IntoIterator<Item = (&'a str, T)>,
) -> Vec<T> {
    let rows: Vec<_> = session.into_iter().collect();
    let mut remaining: HashMap<_, _> = rows.iter().copied().collect();
    let mut result: Vec<_> = base
        .into_iter()
        .map(|(id, fallback)| super::inherit::field(remaining.remove(id), || fallback))
        .collect();
    result.extend(rows.into_iter().filter_map(|(id, _)| remaining.remove(id)));
    result
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

pub(crate) fn register(seen: &mut HashSet<String>, id: &str) -> Result<(), String> {
    if !seen.insert(id.to_owned()) {
        return Err(format!("duplicate context section '{id}'"));
    }
    Ok(())
}

pub(crate) fn valid_overlay(value: &str) -> bool {
    use crate::{
        agent_definition::instruction_constants::RUN_ADDITIONAL_INSTRUCTIONS_MAX_BYTES,
        agent_mode::definition,
        js_json_utf16::{text_size, units},
    };
    definition::valid_text(&units(value), false)
        && u32::try_from(text_size(value).1).is_ok_and(|len| len <= RUN_ADDITIONAL_INSTRUCTIONS_MAX_BYTES)
}
