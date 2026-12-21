use super::assert;
use crate::io::bridge::sync_policy::Fault;
use std::collections::HashMap;

pub fn abort_code(code: &str, closing: bool) -> Result<(), Fault> {
    let message = if closing {
        format!("close ended the call with \"{code}\" instead of a stable abort code")
    } else {
        format!("an aborted call surfaced \"{code}\" instead of a stable abort code")
    };
    assert(
        matches!(
            code,
            crate::embedding::errors::ABORTED
                | "ABORTED"
                | "RUNTIME_OPERATION_ABORTED"
                | "RUNTIME_CLOSING"
                | "RUNTIME_CLOSED"
        ),
        &message,
    )
}

pub fn abort_dispatch(sent: f64, inputs: f64, attempts: f64, limit: f64) -> Result<(), Fault> {
    assert(
        sent < inputs,
        "every input reached the provider despite the abort; unsent batches must stay unsent",
    )?;
    let planned = (inputs / limit).ceil();
    assert(
        attempts <= planned,
        &format!("{attempts} attempts were spent for a call that plans {planned} batches"),
    )
}

pub fn retry_groups(rows: &[(String, bool)]) -> Result<(), Fault> {
    assert(
        rows.len() >= 2,
        "the retry scenario spent a single attempt, so no retry was exercised",
    )?;
    let mut indexes = HashMap::new();
    let mut groups = Vec::new();
    for (signature, success) in rows {
        let next = groups.len();
        let index = *indexes.entry(signature).or_insert(next);
        if index == next {
            groups.push((signature, 0, false));
        }
        if let Some((_, succeeded, last_succeeded)) = groups.get_mut(index) {
            *succeeded += usize::from(*success);
            *last_succeeded = *success;
        }
    }
    for (signature, succeeded, last_succeeded) in groups {
        assert(
            succeeded <= 1,
            &format!("batch [{signature}] succeeded {succeeded} times; a succeeded batch is never dispatched again"),
        )?;
        assert(
            succeeded != 1 || last_succeeded,
            &format!("batch [{signature}] was dispatched again after it had already succeeded"),
        )?;
    }
    Ok(())
}

pub fn retry_count(actual: f64, expected: f64) -> Result<(), Fault> {
    assert(
        actual == expected,
        &format!("the scenario spent {actual} attempts, not the declared {expected}"),
    )
}

pub fn dispatch_states(states: &[String]) -> Result<(), Fault> {
    assert(
        !states.is_empty(),
        "no provider attempt was recorded; an embedding attempt must report through the attempt ledger",
    )?;
    for state in states {
        assert(
            matches!(state.as_str(), "not-sent" | "sent" | "unknown"),
            &format!("an attempt recorded the unrecognised dispatch state \"{state}\""),
        )?;
    }
    assert(
        states.iter().any(|state| state == "unknown"),
        "no attempt recorded dispatch state \"unknown\"; a request that never returned must not claim to know \
         whether it reached the provider",
    )
}

pub fn cache_miss(label: &str, hits: f64, dispatched: f64) -> Result<(), Fault> {
    assert(hits == 0.0, &format!("changing {label} still hit the cache"))?;
    assert(
        dispatched >= 1.0,
        &format!("changing {label} produced no new provider batch"),
    )
}

pub fn space_code(code: &str, fallback: bool) -> Result<(), Fault> {
    let message = if fallback {
        "the incompatible call did not fail on space identity".to_owned()
    } else {
        format!("an incompatible expected space was reported as \"{code}\"")
    };
    assert(code == crate::embedding::errors::SPACE_INCOMPATIBLE, &message)
}

pub fn plugin_kind(actual: &str, embedding_only: bool) -> Result<(), Fault> {
    if embedding_only {
        assert(
            actual == "embedding-provider-plugin",
            "the embedding-only scenario must supply an embedding provider plugin",
        )
    } else {
        assert(
            actual == "model-provider-plugin",
            "the generation-only scenario must supply a model provider plugin",
        )
    }
}

pub fn mapped_vector_count(actual: f64, expected: f64) -> Result<(), Fault> {
    assert(
        actual == expected,
        &format!("fixture recorded {actual} provider vectors for {expected} inputs"),
    )
}

pub fn batch_placements(indexes: &[f64], count: f64) -> Result<(), Fault> {
    assert(
        indexes
            .iter()
            .all(|index| index.fract() == 0.0 && *index >= 0.0 && *index < count),
        "a batch carried an item index outside the logical call",
    )?;
    let distinct = indexes
        .iter()
        .map(|index| if *index == 0.0 { 0 } else { index.to_bits() })
        .collect::<std::collections::HashSet<_>>();
    let slots = indexes.len();
    // The index went through Number.isInteger and a range check before counting.
    assert(
        u32::try_from(slots).is_ok_and(|slots| f64::from(slots) == count) && distinct.len() == slots,
        &format!("batching placed {slots} item slots for {count} inputs; each input belongs to exactly one batch"),
    )
}

pub fn check_id(alias: &str) -> String {
    let mut id = String::from("embedding-");
    for character in alias.chars() {
        if character.is_ascii_uppercase() {
            id.push('-');
        }
        id.push(character.to_ascii_lowercase());
    }
    id
}
