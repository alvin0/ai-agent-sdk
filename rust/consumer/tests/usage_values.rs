//! Logical calls and physical attempts from the published counter helpers.
use ai_agent_sdk::{
    AttemptDispatch, Coverage, Usage,
    usage::{
        AttemptEvidence, CallUsage, add_usage_counters, classify_usage_coverage,
        possibly_billed_attempts_without_usage, summarize_model_call_usage,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn expected(key: &str) -> Test<Value> {
    let fixture: Value = serde_json::from_str(include_str!("usage_values.json"))?;
    Ok(fixture.get(key).ok_or("missing recording")?.to_owned())
}

#[derive(Deserialize)]
struct Validation {
    row: Usage,
    present: bool,
    raw: Value,
    normalized: Value,
}
#[derive(Deserialize)]
struct Addition {
    values: Vec<Usage>,
    result: Option<Value>,
    error: Option<String>,
}

#[test]
fn zero_bad_cache_overflow_and_missing_fields_survive_counter_validation() -> Test {
    for case in serde_json::from_value::<Vec<Validation>>(expected("validate")?)? {
        assert_eq!(case.row.has_counters(), case.present);
        assert_eq!(json!(case.row.validate(false)), case.raw);
        assert_eq!(json!(case.row.validate(true)), case.normalized);
    }
    for case in serde_json::from_value::<Vec<Addition>>(expected("addition")?)? {
        match add_usage_counters(&case.values) {
            Ok(total) => assert_eq!(Some(json!(total)), case.result),
            Err(err) => assert_eq!(Some(format!("TypeError: {err}")), case.error),
        }
    }
    Ok(())
}

fn full() -> Usage {
    let mut usage = Usage::new(10, 4);
    usage.total_tokens = Some(21);
    usage.cache_read_tokens = Some(3);
    usage.cache_write_tokens = Some(2);
    usage.reasoning_tokens = Some(1);
    usage
}

fn partial() -> Usage {
    let mut usage = Usage::default();
    usage.input_tokens = Some(8);
    usage.cache_read_tokens = Some(2);
    usage
}

fn attempt(dispatch: AttemptDispatch, coverage: Coverage, reported: Usage) -> AttemptEvidence {
    AttemptEvidence::new(dispatch, coverage, reported)
}

#[test]
fn coverage_and_missing_bills_count_only_possibly_dispatched_attempts() -> Test {
    let missing = attempt(AttemptDispatch::Unknown, Coverage::Missing, Usage::default());
    let complete = attempt(AttemptDispatch::Sent, Coverage::Complete, full());
    let unsent = attempt(AttemptDispatch::NotSent, Coverage::NotApplicable, Usage::default());
    let cache = attempt(AttemptDispatch::Sent, Coverage::Partial, partial());
    let estimate = Some(Usage::new(6, 5));
    let data = [
        vec![],
        vec![unsent],
        vec![complete, unsent],
        vec![missing],
        vec![unsent, missing],
        vec![missing, complete],
        vec![cache],
    ];
    let rows = data.map(|attempts| {
        json!({
            "plain":classify_usage_coverage(&attempts,None),
            "estimate":classify_usage_coverage(&attempts,estimate),
            "missing":possibly_billed_attempts_without_usage(&attempts)
        })
    });
    assert_eq!(json!(rows), expected("classify")?);
    Ok(())
}

#[test]
fn a_logical_estimate_and_physical_retries_contribute_to_the_right_totals() -> Test {
    let missing = attempt(AttemptDispatch::Unknown, Coverage::Missing, Usage::default());
    let complete = attempt(AttemptDispatch::Sent, Coverage::Complete, full());
    let unsent = attempt(AttemptDispatch::NotSent, Coverage::NotApplicable, Usage::default());
    let cache = attempt(AttemptDispatch::Sent, Coverage::Partial, partial());
    let estimate = Some(Usage::new(6, 5));
    let success = CallUsage::new([complete], full(), None);
    let retry = CallUsage::new([cache, complete], full(), None);
    let fallback = CallUsage::new([missing], Usage::default(), estimate);
    let high = Usage::new(9_007_199_254_740_991, 0);
    let overflow = CallUsage::new([attempt(AttemptDispatch::Sent, Coverage::Complete, high)], high, None);
    let skipped = CallUsage::new([unsent], Usage::default(), None);
    let partial = CallUsage::new([cache], partial(), estimate);
    let absent = CallUsage::new([missing], Usage::default(), None);
    let selection = [&success, &retry, &fallback, &partial, &absent].map(CallUsage::budget_token_total);
    assert_eq!(json!(selection), expected("selection")?);
    let data = [
        vec![],
        vec![success.clone()],
        vec![retry],
        vec![fallback.clone()],
        vec![skipped],
        vec![success.clone(), fallback],
        vec![overflow, success],
    ];
    let rows = data
        .iter()
        .map(|calls| -> Test<Value> {
            let summary = summarize_model_call_usage(calls)?;
            Ok(json!({"summary":summary,"totals":summary.get_usage_totals(),
            "authoritative":summary.authoritative_token_usage(),"budget":summary.budget_token_total()}))
        })
        .collect::<Test<Vec<_>>>()?;
    assert_eq!(json!(rows), expected("summary")?);
    Ok(())
}

#[test]
fn ledger_diagnostics_override_apparently_complete_bills() -> Test {
    use ai_agent_sdk::usage::UsageSummary;
    let bill = Usage::new(3, 2);
    let receipt = AttemptEvidence::new(AttemptDispatch::Sent, Coverage::Complete, bill);
    let calls = [CallUsage::new(vec![receipt], bill, None)];
    assert!(UsageSummary::aggregate(&calls, ["SERVER"])?.authoritative);
    for code in ["USAGE_INVALID", "USAGE_COUNTER_OVERFLOW"] {
        let summary = UsageSummary::aggregate(&calls, ["SERVER", code])?;
        assert!(!summary.authoritative);
        assert_eq!(summary.budget_tokens, Some(5));
        assert!(UsageSummary::aggregate(&[], [code])?.authoritative);
    }
    Ok(())
}
