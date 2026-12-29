use crate::embedding::engine::{Advisory, Cancellation, Coverage, Effect, EmbeddingError, Outcome, Source, Usage};
use crate::js_json_utf16;
use serde_json::{Value, json};

pub(super) fn frame(result: Result<Effect, EmbeddingError>, hits: u32, attempts: u32, more: bool) -> String {
    let value = match result {
        Ok(effect) => encode(effect, more),
        Err(error) => json!({"fault": fault(&error)}),
    };
    js_json_utf16::decode(json!({"effect": value, "hits":hits, "attempts":attempts}).to_string())
}

fn encode(effect: Effect, more: bool) -> Value {
    match effect {
        Effect::CheckLengths => json!({"lengths":true}),
        Effect::Read(keys) => json!({"read":keys}),
        Effect::Measure(m) => json!({"measure":{"indexes":m.indexes,"credit":m.credit,"empty":m.empty}}),
        Effect::Send(batch) => json!({"send":{
            "more":more,"id":batch.id, "indexes":batch.indexes, "attempt":batch.attempt, "bytes":batch.bytes,
            "tokens":crate::leaf::retry::number_fact(batch.estimated_tokens),
        }}),
        Effect::Draw(id) => json!({"draw":id}),
        Effect::Wait {
            batch,
            delay_ms,
            attempt,
        } => json!({"wait":{
            "id":batch, "delay":delay_ms, "next":attempt+1,
        }}),
        Effect::Write(id) => json!({"write":id}),
        Effect::End(id, error) => json!({"end":id,"error":error.as_ref().map(fault)}),
        Effect::Pending => json!({"pending":true}),
        Effect::Collect => json!({"collect":true}),
        Effect::Finish(outcome) => json!({"finish":finish(outcome)}),
    }
}

pub(super) fn fault(error: &EmbeddingError) -> Value {
    let mut options = json!({});
    if !error.item_indexes().is_empty()
        && let Some(obj) = options.as_object_mut()
    {
        obj.insert("itemIndexes".into(), json!(error.item_indexes()));
    }
    let kind = match error {
        EmbeddingError::Provider(_) => "provider",
        EmbeddingError::Cancelled(Cancellation::Wait(_)) => "wait",
        EmbeddingError::Cancelled(Cancellation::Call) => "aborted",
        EmbeddingError::Cancelled(Cancellation::Dispatch(_)) => "batch",
        EmbeddingError::Configuration(_) => "configuration",
        EmbeddingError::Request(_) => "request",
        EmbeddingError::Limit(issue) | EmbeddingError::InvalidVector(issue) => {
            if let Some(limit) = issue.limit
                && let Some(obj) = options.as_object_mut()
            {
                obj.insert("limit".into(), json!(limit));
            }
            if matches!(error, EmbeddingError::Limit(_)) {
                "request"
            } else {
                "batch"
            }
        }
    };
    json!({"kind":kind, "code":error.code(), "message":error.to_string(), "options":options})
}

fn finish(outcome: Outcome) -> Value {
    let warnings = outcome
        .warnings
        .into_iter()
        .map(|advisory| match advisory {
            Advisory::Provider(id) => json!(id),
            Advisory::Sdk(w) => json!({"code":w.code,"itemIndexes":w.item_indexes,"message":w.message}),
        })
        .collect::<Vec<_>>();
    json!({"runs":runs(&outcome.sources), "warnings":warnings, "usage":usage(outcome.usage)})
}

// Consecutive references to the same source travel together.
fn runs(mut sources: &[Source]) -> Vec<(Option<u32>, u32, usize)> {
    let mut result = Vec::new();
    let location = |source| match source {
        Source::Cache(index) => (None, index),
        Source::Provider(batch, offset) => (Some(batch), offset),
    };
    while let Some((first, rest)) = sources.split_first() {
        let (batch, start) = location(*first);
        let mut next = start;
        let count = 1 + rest
            .iter()
            .take_while(|&&source| {
                next = next.saturating_add(1);
                location(source) == (batch, next)
            })
            .count();
        result.push((batch, start, count));
        sources = sources.get(count..).unwrap_or_default();
    }
    result
}

fn usage(usage: Usage) -> Value {
    let status = match usage.status {
        Coverage::Missing => "missing",
        Coverage::Partial => "partial",
        Coverage::Complete => "complete",
    };
    let mut fields = serde_json::Map::new();
    fields.insert("status".into(), json!(status));
    if let Some(counters) = usage.tokens {
        let mut tokens = json!({"inputTokens":counters.input_tokens});
        if let Some(total) = counters.total_tokens
            && let Some(obj) = tokens.as_object_mut()
        {
            obj.insert("totalTokens".into(), json!(total));
        }
        fields.insert("tokens".into(), tokens);
    }
    fields.insert("batches".into(), usage.batches.into());
    fields.insert("batchesWithUsage".into(), usage.batches_with_usage.into());
    fields.insert("providerAttempts".into(), usage.provider_attempts.into());
    fields.insert("inputsFromCache".into(), usage.inputs_from_cache.into());
    fields.insert("inputsFromProvider".into(), usage.inputs_from_provider.into());
    Value::Object(fields)
}
