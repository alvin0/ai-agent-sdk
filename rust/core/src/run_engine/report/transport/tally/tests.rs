//! A physical attempt can end on either side of the stream chunk.
use super::{Counters, Coverage, Transport};
use serde_json::{Value, json};

fn attempt(number: u32, reported: Value, coverage: &str) -> Value {
    json!({
        "attemptNumber": number, "attemptId": number.to_string(), "spanId":"span", "startedAt":"a",
        "endedAt":"b", "durationMs": 1, "dispatchState":"sent", "status":"success",
        "reported": reported, "coverage": coverage,
    })
}

fn first() -> Value {
    attempt(1, json!({"inputTokens": 3}), "partial")
}

#[test]
fn keeps_ambiguous_usage_at_the_call_even_after_both_attempts_end() -> serde_json::Result<()> {
    let transport: Transport = serde_json::from_value(json!({
        "open": [null,null,null], "dispatched":true, "usageAt":[[3,1]],
        "attempts":[first(),attempt(3, json!({}), "missing"),attempt(2, json!({}), "missing")]
    }))?;
    for total in [10, 11] {
        let usage = serde_json::from_value(json!({"inputTokens":7,"outputTokens":4,"totalTokens":total}))?;
        let settlement = transport.tally().settle(Vec::new(), Some(&usage), false);
        let Some(settlement) = settlement else {
            return Err(serde::de::Error::custom("missing settlement"));
        };
        let counts = settlement.totals.reported;
        assert_eq!(counts.input_tokens, Some(7.));
        assert_eq!(counts.output_tokens, Some(4.));
        assert_eq!(counts.total_tokens, (total == 11).then_some(11.));
        assert_eq!(settlement.totals.missing, 2);
        assert_eq!(settlement.totals.coverage, Coverage::Partial);
        assert!(
            settlement
                .rows
                .iter()
                .skip(1)
                .all(|row| row.counters == Counters::default())
        );
    }
    Ok(())
}

#[test]
fn credits_the_retry_and_the_original_attempt_once() -> serde_json::Result<()> {
    let transport: Transport = serde_json::from_value(json!({
        "open": [null,null], "dispatched":true, "usageAt":[[1,1],[2,1]],
        "attempts":[first(),attempt(2, json!({"inputTokens":7}), "partial")]
    }))?;
    let first = Counters {
        input_tokens: Some(3.),
        output_tokens: Some(2.),
        total_tokens: Some(5.),
        ..Counters::default()
    };
    let usage = serde_json::from_value(json!({"inputTokens":7,"outputTokens":4,"totalTokens":11}))?;
    let settlement = transport
        .tally()
        .settle(vec![first.validate(false)], Some(&usage), true);
    let Some(settlement) = settlement else {
        return Err(serde::de::Error::custom("missing settlement"));
    };
    assert_eq!(settlement.totals.reported.input_tokens, Some(10.));
    assert_eq!(settlement.totals.reported.output_tokens, Some(6.));
    assert_eq!(settlement.totals.reported.total_tokens, Some(16.));
    assert_eq!(settlement.rows.first().map(|row| row.counters), Some(first));
    assert!(!settlement.totals.exact);
    Ok(())
}

#[test]
fn a_later_reservation_can_finish_while_the_first_remains_open() -> serde_json::Result<()> {
    let transport: Transport = serde_json::from_value(json!({
        "open": [null,null], "dispatched":true, "usageAt":[[2,1],[2,2]],
        "attempts":[attempt(2, json!({}), "missing"),first()]
    }))?;
    assert_eq!(transport.tally().targets, vec![Some(1), Some(2)]);
    Ok(())
}

#[test]
fn teardown_does_not_certify_a_call_with_a_complete_attempt() -> serde_json::Result<()> {
    let counters = json!({"inputTokens":3,"outputTokens":2,"totalTokens":5});
    let transport: Transport = serde_json::from_value(json!({
        "open":[null],"dispatched":true,"usageAt":[[1,1]],
        "attempts":[attempt(1,counters.clone(),"complete")]
    }))?;
    let usage = serde_json::from_value(counters)?;
    let settled = transport.tally().settle(vec![], Some(&usage), true);
    let Some(settled) = settled else {
        return Err(serde::de::Error::custom("missing settlement"));
    };
    assert_eq!(settled.totals.coverage, Coverage::Partial);
    assert_eq!(settled.rows.first().map(|row| row.coverage), Some(Coverage::Complete));
    assert_eq!(settled.totals.reported.total_tokens, Some(5.));
    assert!(!settled.totals.exact);
    Ok(())
}

#[test]
fn a_bad_cumulative_total_stays_absent_on_the_call_and_the_attempt() -> serde_json::Result<()> {
    let transport: Transport = serde_json::from_value(json!({
        "open":[null],"dispatched":true,"usageAt":[[1,0],[1,1]],"attempts":[first()]
    }))?;
    let partial = Counters {
        input_tokens: Some(3.),
        output_tokens: Some(1.),
        total_tokens: Some(4.),
        ..Counters::default()
    };
    let usage = serde_json::from_value(json!({"inputTokens":3,"outputTokens":2,"totalTokens":4}))?;
    let Some(settled) = transport
        .tally()
        .settle(vec![partial.validate(false)], Some(&usage), false)
    else {
        return Err(serde::de::Error::custom("missing settlement"));
    };
    let Some(credited) = settled.rows.first() else {
        return Err(serde::de::Error::custom("missing attempt"));
    };
    assert_eq!(credited.diagnostic, Some("USAGE_INVALID"));
    assert_eq!(credited.counters.total_tokens, None);
    assert_eq!(credited.counters.output_tokens, Some(2.));
    assert_eq!(settled.totals.reported, credited.counters);
    let mut run = crate::run_engine::usage::Usage::default();
    let evidence = settled.charge(&mut run);
    assert!(!evidence.authoritative);
    assert_eq!(evidence.reported.total_tokens, None);
    assert_eq!(run.finish().reported.output_tokens.and_then(|n| n.as_f64()), Some(2.));
    Ok(())
}
