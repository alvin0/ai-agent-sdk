use super::classification::Coverage;
use super::{COUNTER_COUNT, MISSING, UsageValidation, safe_sum};

const MISSING_COVERAGE: u8 = 0;
const PARTIAL: u8 = 1;
const COMPLETE: u8 = 2;
const NOT_APPLICABLE: u8 = 3;
const ESTIMATED: u8 = 4;

impl super::UsageCounters {
    /// The own counters of a report, completed by those of its stream.
    pub(crate) fn completed_by(self, stream: Self) -> Self {
        let mut counters = self.values();
        for (slot, value) in counters.iter_mut().zip(stream.values()) {
            *slot = slot.or(value);
        }
        Self::from_values(counters).validate(true).counters
    }

    pub(crate) fn lower_bound(self, direct: Self) -> Self {
        let mut counters = self.values();
        for (slot, value) in counters.iter_mut().zip(direct.values()) {
            if let Some(value) = value {
                *slot = Some(js_max(slot.unwrap_or_default(), value));
            }
        }
        Self::from_values(counters).validate(false).counters
    }
}

pub fn usage_coverage_decisions() -> [u8; 16] {
    std::array::from_fn(|facts| {
        match Coverage::classify(facts & 1 != 0, facts & 2 != 0, facts & 4 != 0, facts & 8 != 0) {
            Coverage::NotApplicable => NOT_APPLICABLE,
            Coverage::Complete => COMPLETE,
            Coverage::Partial => PARTIAL,
            Coverage::Estimated => ESTIMATED,
            Coverage::Missing => MISSING_COVERAGE,
        }
    })
}

/// The maximum of overlapping usage evidence is a lower bound, including for total.
pub fn merge_usage_counter_rows(rows: &[f64]) -> Option<[f64; 10]> {
    let (attempts, call) = rows.split_at_checked(COUNTER_COUNT)?;
    let attempts: [f64; COUNTER_COUNT] = attempts.try_into().ok()?;
    let call: [f64; COUNTER_COUNT] = call.try_into().ok()?;
    let mut merged = [MISSING; COUNTER_COUNT];
    for ((attempt, direct), result) in attempts.into_iter().zip(call).zip(&mut merged) {
        *result = if direct == MISSING {
            attempt
        } else {
            let left = if attempt == MISSING { 0.0 } else { attempt };
            js_max(left, direct)
        };
    }
    let validation = UsageValidation::read(merged, false);
    let supplemented = validation.invalid_fields != 0 || validation.invalid_relationships != 0 || merged != attempts;
    let [a, b, c, d, e, f, g, h, i] = validation.encode();
    Some([a, b, c, d, e, f, g, h, i, f64::from(u8::from(supplemented))])
}

fn js_max(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        return f64::NAN;
    }
    if left == 0.0 && right == 0.0 {
        return if left.is_sign_negative() && right.is_sign_negative() {
            -0.0
        } else {
            0.0
        };
    }
    left.max(right)
}

/// Flat triples of attempt count, coverage discriminant and possibly billed attempts.
pub fn usage_coverage_rollup(rows: &[f64]) -> [f64; 7] {
    let mut totals = [0.0; 7];
    for &[attempts, coverage, billed] in rows.as_chunks::<3>().0 {
        let [sends, complete, partial, estimated, missing, idle, unreported] = &mut totals;
        *sends += attempts;
        *unreported = safe_sum(*unreported, billed).value;
        let class = match coverage {
            2.0 => Coverage::Complete,
            1.0 => Coverage::Partial,
            4.0 => Coverage::Estimated,
            0.0 => Coverage::Missing,
            3.0 => Coverage::NotApplicable,
            _ => continue,
        };
        *class.bucket([complete, partial, estimated, missing, idle]) += 1.0;
    }
    totals
}

pub const OPERATION_KINDS: usize = super::operation_kinds::OPERATION_KINDS.len();
pub const OPERATION_WIDTH: usize = 6;

/// Each byte identifies one operation kind and outcome. Ordinal zero in each group is the total.
pub fn operation_status_rollup(rows: &[u8]) -> [f64; OPERATION_KINDS * OPERATION_WIDTH] {
    let mut counts = [0.0; OPERATION_KINDS * OPERATION_WIDTH];
    for &row in rows {
        let index = usize::from(row);
        let slot = index % OPERATION_WIDTH;
        if slot != 0
            && let Some(count) = counts.get_mut(index)
        {
            *count += 1.0;
            if let Some(total) = counts.get_mut(index - slot) {
                *total += 1.0;
            }
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::{
        MISSING, merge_usage_counter_rows, operation_status_rollup, usage_coverage_decisions, usage_coverage_rollup,
    };

    #[test]
    fn merges_without_inventing_exact_totals() -> Result<(), &'static str> {
        let result = merge_usage_counter_rows(&[
            1.0, MISSING, 1.0, MISSING, MISSING, MISSING, MISSING, 2.0, MISSING, MISSING, MISSING, MISSING,
        ])
        .ok_or("valid widths")?;
        assert_eq!(
            result,
            [1.0, 2.0, MISSING, MISSING, MISSING, MISSING, 0.0, 4.0, 0.0, 1.0]
        );
        let zero = merge_usage_counter_rows(&[
            -0.0, MISSING, MISSING, MISSING, MISSING, MISSING, -0.0, MISSING, MISSING, MISSING, MISSING, MISSING,
        ])
        .ok_or("valid widths")?;
        assert!(zero[0].is_sign_negative());
        assert_eq!(zero[9], 0.0);
        Ok(())
    }

    #[test]
    fn rolls_up_coverage_and_outcomes() {
        let coverage = usage_coverage_decisions();
        assert_eq!(coverage[0], 3);
        assert_eq!(coverage[1], 0);
        assert_eq!(coverage[15], 2);
        assert_eq!(coverage[13], 1);
        assert_eq!(coverage[9], 4);
        assert_eq!(
            usage_coverage_rollup(&[2.0, 1.0, 1.0, 0.0, 3.0, 0.0]),
            [2.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0]
        );
        assert_eq!(
            &operation_status_rollup(&[1, 7, 7, 14])[..18],
            &[
                1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0
            ]
        );
    }
}
