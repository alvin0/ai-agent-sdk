use ai_agent_sdk::core::{
    accounting::event_buffer::EventBuffer,
    compaction_config::{Fact, error_details, validate_compaction_config},
};
use serde_json::{Value, json};
use std::{collections::VecDeque, error::Error};

#[test]
fn replays_compaction_config_from_typescript() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/memory/compaction-config-glue.json"
    ))?;
    for row in rows {
        let input = row.get("input").ok_or("input")?;
        let mut reads = Vec::new();
        let mut values = serde_json::Map::new();
        let fault = validate_compaction_config(|fact, default| -> Result<f64, Box<dyn Error>> {
            let key = fact_name(fact);
            if !input.is_null() {
                reads.push(key);
            }
            let raw = input.get(key);
            match fact {
                Fact::HasRetainRatio
                | Fact::HasRetainTokens
                | Fact::HasProvider
                | Fact::HasModel
                | Fact::HasSummaryTimeout => return Ok(f64::from(raw.is_some())),
                Fact::Provider | Fact::Model | Fact::Effort => return Ok(0.0),
                _ => {}
            }
            let value = raw.cloned().unwrap_or_else(|| default_value(fact, default));
            if !value.is_null() {
                values.insert(key.to_owned(), value.clone());
            }
            Ok(value.as_f64().unwrap_or(if matches!(fact, Fact::Auto) {
                0.0
            } else {
                f64::NEG_INFINITY
            }))
        })?;
        assert_eq!(row.get("reads"), Some(&json!(reads)));
        if let Some(fault) = fault {
            let (name, message) = error_details(fault);
            assert_eq!(row.get("error"), Some(&json!({"name":name,"message":message})));
        } else {
            check_config_values(&row, &values)?;
        }
    }
    Ok(())
}

fn default_value(fact: Fact, value: f64) -> Value {
    if matches!(fact, Fact::Auto) {
        json!(value != 0.0)
    } else {
        json!(value)
    }
}

fn check_config_values(row: &Value, values: &serde_json::Map<String, Value>) -> Result<(), Box<dyn Error>> {
    let expected = row.get("value").and_then(Value::as_object).ok_or("config value")?;
    assert_eq!(values.len(), expected.len());
    for (key, value) in values {
        let expected = expected.get(key).ok_or("config field")?;
        if expected.is_number() {
            assert_eq!(value.as_f64(), expected.as_f64());
        } else {
            assert_eq!(value, expected);
        }
    }
    Ok(())
}

fn fact_name(fact: Fact) -> &'static str {
    match fact {
        Fact::HasRetainRatio | Fact::RetainRatio => "retainRatio",
        Fact::HasRetainTokens | Fact::RetainTokens => "retainTokens",
        Fact::HasProvider | Fact::Provider => "summarizationProvider",
        Fact::HasModel | Fact::Model => "summarizationModel",
        Fact::HasSummaryTimeout | Fact::SummaryTimeout => "summaryTimeoutMs",
        Fact::Auto => "auto",
        Fact::MaxInputTokens => "maxInputTokens",
        Fact::ThresholdRatio => "thresholdRatio",
        Fact::Effort => "summarizationEffort",
        Fact::MaxSummaryTokens => "maxSummaryTokens",
        Fact::CompactionRetries => "compactionRetries",
        Fact::MaxOverflowRetries => "maxOverflowRetries",
        Fact::MaxSummaryInputChars => "maxSummaryInputChars",
        Fact::MaxSummaryRequestChars => "maxSummaryRequestChars",
        Fact::MaxSummaryRequestBytes => "maxSummaryRequestBytes",
        Fact::MaxSummaryResponseBytes => "maxSummaryResponseBytes",
        Fact::MaxSummaryStreamEvents => "maxSummaryStreamEvents",
        Fact::TeardownTimeout => "teardownTimeoutMs",
        Fact::MaxToolResultChars => "maxToolResultChars",
        Fact::CompareRatios => "",
    }
}

#[test]
fn replays_event_buffer_from_typescript() -> Result<(), Box<dyn Error>> {
    let record: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/accounting/event-buffer-glue.json"
    ))?;
    let input = record.get("input").and_then(Value::as_array).ok_or("input")?;
    let mut state = EventBuffer::new(2.0, 12.0);
    let mut values = VecDeque::new();
    let mut outcomes = Vec::new();
    for value in input.iter().take(3) {
        if state.enqueue_json(&serde_json::to_string(value)?) {
            outcomes.push(json!("accepted"));
            values.push_back(value);
        } else {
            outcomes.push(json!({"name":"AgentSdkError","code":"LEDGER_LIMIT_EXCEEDED",
                "message":"public run event buffer exceeded its resource limit"}));
        }
    }
    assert_eq!(state.take(), 1);
    outcomes.push(json!({"done":false,"value":values.pop_front()}));
    let last = input.get(3).ok_or("last event")?;
    assert!(state.enqueue_json(&serde_json::to_string(last)?));
    values.push_back(last);
    state.close(false);
    while state.take() == 1 {
        outcomes.push(json!({"done":false,"value":values.pop_front()}));
    }
    assert_eq!(record.get("outcomes"), Some(&json!(outcomes)));
    Ok(())
}

#[test]
fn replays_typescript_compaction_checkpoint_metadata() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::memory::compactor::{PRESSURE_BACKOFF_STEPS, checkpoint_bound};

    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/memory/checkpoint-glue.json"
    ))?;
    let rows = recording.get("rows").and_then(Value::as_array).ok_or("rows")?;
    for row in rows {
        let sequences = row
            .pointer("/input/shadowedSeqs")
            .and_then(Value::as_array)
            .ok_or("sequences")?;
        let number = |value: &Value| value.as_f64().unwrap_or(f64::NAN);
        let from = checkpoint_bound(sequences.iter().map(number), true);
        let to = checkpoint_bound(sequences.iter().map(number), false);
        assert_eq!(
            row.pointer("/writes/1/surfaceOp/from").and_then(Value::as_f64),
            Some(from)
        );
        assert_eq!(row.pointer("/writes/1/surfaceOp/to").and_then(Value::as_f64), Some(to));
        assert_eq!(
            row.pointer("/writes/1/surfaceOp/targets"),
            row.pointer("/input/shadowedSeqs")
        );
        assert_eq!(row.pointer("/writes/1/event/message"), recording.get("checkpoint"));
        assert_eq!(row.pointer("/writes/2/event/at"), recording.get("at"));
        assert_eq!(
            row.pointer("/writes/2/event/backoffReason"),
            row.pointer("/input/pressureBackoff")
        );
        let cooldown = row
            .pointer("/input/pressureBackoff")
            .map(|_| json!(PRESSURE_BACKOFF_STEPS));
        assert_eq!(row.pointer("/writes/2/event/cooldownSteps"), cooldown.as_ref());
    }
    Ok(())
}
