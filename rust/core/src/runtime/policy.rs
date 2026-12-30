//! Synchronous decisions whose operands may be lazy JavaScript properties.

use super::decision_codes::{CATALOG, COVERAGE, FINISH_STATUS, PREPARED, ROUTE, ROW, SNAPSHOT};

pub fn decide<E>(operation: u32, mut read: impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    match operation {
        ROUTE => route(&mut read),
        CATALOG => catalog(&mut read),
        ROW => row(&mut read),
        SNAPSHOT => snapshot(&mut read),
        PREPARED => prepared(&mut read),
        COVERAGE => call_coverage(&mut read),
        6 => attempt_admission(&mut read),
        FINISH_STATUS => status(&mut read),
        _ => Ok(u32::MAX),
    }
}

pub(crate) enum Route {
    Vacant,
    Invalid,
    Duplicate,
}

pub(crate) fn registration_route(nonempty: bool, duplicate: bool, occupied: bool) -> Route {
    if !nonempty {
        return Route::Invalid;
    }
    if duplicate || occupied {
        return Route::Duplicate;
    }
    Route::Vacant
}

fn route<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    let nonempty = read(0)? != 0;
    let duplicate = nonempty && read(1)? != 0;
    let occupied = nonempty && !duplicate && read(2)? != 0 && read(3)? == 0;
    Ok(match registration_route(nonempty, duplicate, occupied) {
        Route::Vacant => 0,
        Route::Invalid => 1,
        Route::Duplicate => 2,
    })
}

fn catalog<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    use crate::composition::registry::catalog::{CatalogFact, Violation, extent};
    let violation = extent(|fact| {
        let key = match fact {
            CatalogFact::Array => 0,
            CatalogFact::RowsExceeded => 1,
            CatalogFact::BytesExceeded => 2,
        };
        read(key).map(|value| value != 0)
    })?;
    Ok(violation.map_or(0, Violation::status))
}

fn row<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    use crate::composition::registry::catalog::{EntryFact, Violation, entry};
    let violation = entry(|fact| {
        let key = match fact {
            EntryFact::Owner => 0,
            EntryFact::Id => 1,
            EntryFact::Label => 2,
            EntryFact::Seen => 3,
        };
        read(key).map(|value| value != 0)
    })?;
    Ok(violation.map_or(0, Violation::status))
}

fn snapshot<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    if read(0)? == 0 || read(1)? == 0 || read(2)? == 0 || read(3)? == 0 {
        return Ok(1);
    }
    // State is captured as an ordinal, with zero for unsupported states.
    Ok(u32::from(
        !(1..=5).contains(&read(4)?) || read(5)? == 0 || read(6)? == 0 || read(7)? == 0,
    ))
}

fn prepared<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    use super::plugin::{Dispatch, dispatch};
    Ok(match dispatch(read(0)? != 0, || read(1).map(|value| value != 0))? {
        Dispatch::Ready => 0,
        Dispatch::Repeated => 1,
        Dispatch::Changed => 2,
    })
}

fn call_coverage<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    // Matches AttemptCoverage discriminants, with 4 delegating to the attempt rollup.
    if read(0)? != 0 || read(1)? != 0 {
        return Ok(4);
    }
    Ok(match read(2)? {
        0 if read(3)? != 0 => 3,
        0 => 0,
        1 => 1,
        _ => 2,
    })
}

fn attempt_admission<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    // Audit checkpoints gate transport before dispatch. Operational delivery proceeds immediately.
    Ok(u32::from(read(0)? != 0))
}

fn status<E>(read: &mut impl FnMut(u32) -> Result<u32, E>) -> Result<u32, E> {
    if read(0)? != 0 {
        return Ok(2);
    }
    Ok(u32::from(read(1)? != 0))
}

const OUTPUT_KINDS: [&str; 5] = [
    "text-delta",
    "reasoning-delta",
    "image-delta",
    "tool-call-delta",
    "block-end",
];

/// Output chunks are the first evidence that a call or attempt produced model content.
pub fn call_output(kind: &str) -> bool {
    OUTPUT_KINDS.contains(&kind)
}

/// Use microseconds for published timing and keep it within the full elapsed interval.
pub fn call_first_output_ms(started: f64, first: f64, duration: f64) -> f64 {
    let measured = ((first - started) * 1000.0).floor() / 1000.0;
    if measured.is_nan() || duration.is_nan() {
        return f64::NAN;
    }
    measured.max(0.0).min(duration)
}

/// The native SDK binding remains selected for the lifetime of its JavaScript module.
pub fn preserve_runtime_backend(selected: Option<&str>) -> bool {
    selected == Some("native")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingPersistence {
    Available,
    Disabled,
    WithFinalizers,
}

/// WASM handles can persist only when the binding and the current host provide finalizers.
pub fn binding_persistence(backend: Option<&str>, can_finalize: bool) -> BindingPersistence {
    match (backend, can_finalize) {
        (Some("wasm"), true) => BindingPersistence::WithFinalizers,
        (Some("wasm"), false) => BindingPersistence::Disabled,
        _ => BindingPersistence::Available,
    }
}
