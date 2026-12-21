//! Roll up overlapping attempts and logical calls without charging them twice.
use super::{MISSING, safe_sum};

/// The stream contains each logical total (presence, value), its attempt count,
/// and its attempt totals (presence, value pairs). The result contains the budget
/// or negative infinity for absence, followed by the ordered overflow diagnostics
/// (0 for attempt, 1 for logical).
pub fn rollup_budget(rows: &[f64]) -> Vec<f64> {
    let mut cursor = rows.iter().copied();
    let mut diagnostics = Vec::new();
    let mut total = None;
    while let (Some(logical), Some(count)) = (next_total(&mut cursor), cursor.next()) {
        let mut attempts = None;
        let mut left = count;
        while left > 0.0 {
            let Some(tokens) = next_total(&mut cursor) else {
                return Vec::new();
            };
            if accumulate(&mut attempts, tokens) {
                diagnostics.push(0.0);
            }
            left -= 1.0;
        }
        if accumulate(&mut total, contribution(attempts, logical)) {
            diagnostics.push(1.0);
        }
    }
    let mut result = Vec::with_capacity(diagnostics.len() + 1);
    result.push(total.unwrap_or(MISSING));
    result.extend(diagnostics);
    result
}

fn next_total(cursor: &mut impl Iterator<Item = f64>) -> Option<Option<f64>> {
    let present = cursor.next()?;
    Some((present == 1.0).then_some(cursor.next()?))
}

fn max(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.max(right)
    }
}

fn contribution(attempts: Option<f64>, logical: Option<f64>) -> Option<f64> {
    logical.map_or(attempts, |logical| Some(max(logical, attempts.unwrap_or(0.0))))
}

fn accumulate(total: &mut Option<f64>, contribution: Option<f64>) -> bool {
    let Some(added) = contribution else { return false };
    let result = safe_sum(total.unwrap_or(0.0), added);
    *total = Some(result.value);
    result.overflow
}

/// Combine already selected, disjoint evidence with a total reported by the provider.
pub fn project_budget(components: &[f64], reported_total: f64) -> f64 {
    max(super::sum_budget_buckets(components), reported_total)
}
