//! Catalog capacity and inheritance shared by the ordered and plain paths.
use super::metadata::MetadataValidation as Validation;

fn present(value: f64) -> bool {
    !value.is_nan()
}

fn positive(value: f64) -> bool {
    value > 0. && value <= 9_007_199_254_740_991. && value.fract() == 0.
}

fn route(row: &[f64]) -> usize {
    let [_, fallback, ceiling, declared, output, own, ..] = *row else {
        return 0;
    };
    if !present(fallback) {
        return 0;
    }
    if present(ceiling) {
        let clamped = fallback.min(ceiling);
        if ceiling < fallback || (own >= clamped && own < ceiling) {
            2
        } else {
            1
        }
    } else if present(declared) || !present(output) || output.max(own) < fallback {
        1
    } else {
        0
    }
}

#[must_use]
pub fn catalog_window(row: &[f64]) -> u32 {
    let [
        _,
        fallback,
        _,
        _,
        _,
        _,
        soft,
        maximum,
        standard,
        exact,
        output_limit,
        route_output,
    ] = *row
    else {
        return 1;
    };
    let route = route(row);
    let default = if present(soft) { 6 } else { route };
    let window = if present(exact) { 9 } else { default };
    let Some((&value, &default_value)) = row.get(window).zip(row.get(default)) else {
        return 1;
    };
    for (key, candidate) in [(1, value), (2, default_value), (3, maximum), (4, standard)] {
        if present(candidate) && !positive(candidate) {
            return key;
        }
    }
    if value > maximum || default_value > maximum {
        return 5;
    }
    let dropped = route == 0 && present(fallback);
    let slots = u32::try_from(window | default << 4).unwrap_or_default();
    // Default output is advisory. Predict the inherited choice from the
    // first ceiling read. Accessors can change that value after validation.
    let output = catalog_output(output_limit, route_output, value, dropped);
    (slots << 4) | (u32::from(dropped) << 12) | (u32::from(standard < value) << 13) | (output << 14)
}

#[must_use]
pub fn catalog_output(ceiling: f64, fallback: f64, window: f64, dropped: bool) -> u32 {
    let limit = if dropped { ceiling } else { window };
    let fits = |n| present(n) && (!present(limit) || n < limit);
    if fits(ceiling) {
        1
    } else if fits(fallback) {
        2
    } else {
        0
    }
}

/// Capacity check for captured primitive records. The full validation path
/// keeps observable reads for accessors, custom capabilities and exotic data.
#[must_use]
pub fn capacity(window: f64, maximum: f64, requested: f64, ceiling: f64) -> Validation {
    if present(requested) && !positive(requested) {
        Validation::DefaultOutput
    } else if present(ceiling) && !positive(ceiling) {
        Validation::MaxOutput
    } else if requested > ceiling {
        Validation::OutputCeiling
    } else if present(window) && (requested >= window || ceiling >= if present(maximum) { maximum } else { window }) {
        Validation::InputHeadroom
    } else {
        Validation::Valid
    }
}

pub(crate) fn window_error(plan: u32) -> Option<(&'static str, &'static str)> {
    Some(match plan {
        1 => ("TypeError", "contextWindow must be a positive safe integer"),
        2 => ("TypeError", "defaultContextWindow must be a positive safe integer"),
        3 => ("TypeError", "maxContextWindow must be a positive safe integer"),
        4 => ("TypeError", "standardPriceInputTokens must be a positive safe integer"),
        5 => ("RangeError", "contextWindow exceeds maxContextWindow"),
        _ => return None,
    })
}

mod packet;
pub use packet::packet;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_or_drop_route_window() {
        let n = f64::NAN;
        let reply = catalog_window(&[n, 500., 1000., n, n, 600., n, 1000., n, n, n, n]);
        assert_eq!((reply >> 4) & 255, 0x22);
        let dropped = catalog_window(&[n, 500., n, n, 500., n, n, n, n, n, n, n]);
        assert_eq!(dropped, 4096);
        assert_eq!(catalog_output(500., 100., n, true), 2);
        assert_eq!(capacity(600., 1000., 400., 900.) as u32, 0);
        assert_eq!(capacity(600., n, 400., 600.) as u32, Validation::InputHeadroom as u32);
    }
}
