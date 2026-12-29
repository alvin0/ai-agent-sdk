//! Project typed results onto the frozen TypeScript fixtures for comparison.
use ai_agent_sdk::embedding::{Coverage, EmbeddingMany};
use serde_json::{Value, json};

pub(super) fn report(output: &EmbeddingMany) -> (Value, Vec<Value>) {
    let usage = &output.usage;
    let status = match usage.status {
        Coverage::Complete => "complete",
        Coverage::Missing => "missing",
        Coverage::Partial => "partial",
    };
    let mut data = json!({
        "status":status, "batches":usage.batches, "batchesWithUsage":usage.batches_with_usage,
        "providerAttempts":usage.provider_attempts,"inputsFromCache":usage.inputs_from_cache,
        "inputsFromProvider":usage.inputs_from_provider,
    });
    if let Some(counts) = usage.tokens
        && let Some(fields) = data.as_object_mut()
    {
        let mut tokens = json!({"inputTokens":counts.input_tokens});
        if let Some(total) = counts.total_tokens
            && let Some(object) = tokens.as_object_mut()
        {
            object.insert("totalTokens".into(), json!(total));
        }
        fields.insert("tokens".into(), tokens);
    }
    let warnings = output
        .warnings
        .iter()
        .map(|w| {
            json!({
                "code":w.code,"message":w.message,"itemIndexes":w.item_indexes
            })
        })
        .collect();
    (data, warnings)
}
