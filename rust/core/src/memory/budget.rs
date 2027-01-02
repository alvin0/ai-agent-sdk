use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct CompactionBudgetInput {
    pub context: Option<(f64, f64)>,
    pub max_input_tokens: Option<f64>,
    pub threshold_ratio: f64,
    pub retain_tokens: Option<f64>,
    pub retain_ratio: f64,
    pub total_tokens: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCompactionBudget;

impl fmt::Display for InvalidCompactionBudget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid compaction budget operands")
    }
}

impl std::error::Error for InvalidCompactionBudget {}

impl CompactionBudgetInput {
    /// An unbounded context cannot trigger automatic compaction.
    pub(crate) fn bounded(window: bool, maximum: bool) -> bool {
        window || maximum
    }
}

/// Return the compaction threshold and retained token count.
pub fn resolve_compaction_budget(input: CompactionBudgetInput) -> Option<[f64; 2]> {
    let input_window = input.context.map(|(context, reserve)| js_max(1.0, context - reserve));
    let threshold = match (input.max_input_tokens, input.context, input_window) {
        (Some(limit), _, Some(window)) => js_min(limit, window),
        (Some(limit), _, None) => limit,
        (None, Some((context, _)), Some(window)) => js_min(window, (context * input.threshold_ratio).floor()),
        _ => return None,
    };
    let inferred =
        input_window.unwrap_or_else(|| js_max(input.total_tokens, (threshold / input.threshold_ratio).ceil()));
    let retained = input
        .retain_tokens
        .unwrap_or_else(|| (inferred * input.retain_ratio).floor());
    Some([threshold, js_max(1.0, retained)])
}

/// Presence bits distinguish absent values from IEEE values including NaN.
pub fn resolve_compaction_budget_packed(
    present: u32,
    operands: &[f64],
) -> Result<Option<[f64; 2]>, InvalidCompactionBudget> {
    if present & !7 != 0 {
        return Err(InvalidCompactionBudget);
    }
    let [
        context,
        reserve,
        threshold,
        threshold_ratio,
        retained,
        retain_ratio,
        total,
    ] = *operands
    else {
        return Err(InvalidCompactionBudget);
    };
    Ok(resolve_compaction_budget(CompactionBudgetInput {
        context: (present & 1 != 0).then_some((context, reserve)),
        max_input_tokens: (present & 2 != 0).then_some(threshold),
        threshold_ratio,
        retain_tokens: (present & 4 != 0).then_some(retained),
        retain_ratio,
        total_tokens: total,
    }))
}

fn js_max(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.max(right)
    }
}

fn js_min(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.min(right)
    }
}

pub fn worth_compacting(saved: f64, cost: f64, turns: f64, token_cost: f64) -> bool {
    !(saved <= 0.0 || cost >= saved * turns * token_cost)
}

#[cfg(test)]
mod tests {
    use super::{resolve_compaction_budget_packed, worth_compacting};

    #[test]
    fn reserves_output_headroom_and_infers_missing_window() {
        let operands = [1000.0, 300.0, 800.0, 0.8, 60.0, 0.2, 1400.0];
        assert_eq!(resolve_compaction_budget_packed(0, &operands), Ok(None));
        assert_eq!(resolve_compaction_budget_packed(1, &operands), Ok(Some([700.0, 140.0])));
        assert_eq!(resolve_compaction_budget_packed(2, &operands), Ok(Some([800.0, 280.0])));
        assert_eq!(resolve_compaction_budget_packed(7, &operands), Ok(Some([700.0, 60.0])));
    }

    #[test]
    fn rejects_ties_and_preserves_unordered_cost_comparisons() {
        assert!(!worth_compacting(0.0, 0.0, 3.0, 1.0));
        assert!(!worth_compacting(4.0, 12.0, 3.0, 1.0));
        assert!(worth_compacting(4.0, 11.0, 3.0, 1.0));
        assert!(worth_compacting(f64::NAN, 11.0, 3.0, 1.0));
    }
}
