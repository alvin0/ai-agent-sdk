//! Testkit assertions on detached provider, usage and observation evidence.
use super::assert;
use crate::io::bridge::sync_policy::Fault;

type Verdict = Result<(), Fault>;

/// Confirm that the scenario actually exercised more than one successful batch.
pub fn batches(sent: f64) -> Verdict {
    assert(
        sent >= 2.0,
        "the batching corpus was sent as a single batch, so no bound was exercised",
    )
}

/// Validate item count and request payload measurements only for non-singletons.
pub fn batch(size: f64, limit: f64) -> Result<bool, Fault> {
    assert(size >= 1.0, "a batch was dispatched carrying no item")?;
    assert(
        size <= limit,
        &format!("a batch carried {size} items, over the declared bound of {limit}"),
    )?;
    Ok(size > 1.0)
}

/// Check the exact same UTF-8 based estimator used by the runtime.
pub fn payload(sizes: &[f64], max_tokens: f64, max_bytes: f64) -> Verdict {
    let tokens: f64 = sizes
        .iter()
        .copied()
        .map(crate::embedding::default_token_estimate)
        .sum();
    let bytes: f64 = sizes.iter().sum();
    assert(
        tokens <= max_tokens,
        &format!("a multi-item batch estimated {tokens} tokens, over the declared bound of {max_tokens}"),
    )?;
    assert(
        bytes <= max_bytes,
        &format!("a multi-item batch carried {bytes} content bytes, over the declared bound of {max_bytes}"),
    )
}

/// Verify peak concurrent physical requests before consuming the memory measurements.
pub fn peak(peak: f64, concurrency: f64) -> Verdict {
    assert(peak >= 1.0, "fixture reported no in-flight attempt at all")?;
    assert(
        peak <= concurrency,
        &format!("{peak} attempts were in flight at once, over the configured bound of {concurrency}"),
    )
}

/// Ensure the concurrency bound leaves part of the corpus undispatched.
pub fn window(concurrency: f64, items: f64, count: f64) -> Verdict {
    let window = concurrency * items;
    assert(
        window < count,
        &format!(
            "the in-flight window of {window} items covers the whole corpus of {count}, so boundedness is untested"
        ),
    )
}

/// The measured peak must be positive and bounded below a whole-corpus allocation.
pub fn memory(peak_bytes: f64, corpus_bytes: f64) -> Verdict {
    assert(peak_bytes > 0.0, "fixture reported no in-flight payload bytes")?;
    assert(
        peak_bytes < corpus_bytes,
        &format!(
            "peak in-flight payload of {peak_bytes} bytes reached the whole corpus of {corpus_bytes}; \
         memory of one logical call must not scale with the corpus"
        ),
    )
}

/// Check independent source counters against the logical input count.
pub fn accounted(hits: f64, misses: f64, count: f64) -> Verdict {
    let total = hits + misses;
    assert(
        total == count,
        &format!(
            "usage accounts for {total} inputs in a call of {count}; cache and provider counts must sum to the call"
        ),
    )
}

/// Verify an unusable usage result and indicate whether tokens must be absent.
pub fn coverage(status: &str) -> Result<bool, Fault> {
    assert(
        matches!(status, "missing" | "partial"),
        &format!("usage the provider did not report was published as \"{status}\""),
    )?;
    Ok(status == "missing")
}

/// Check a missing or partial usage report's input counter.
pub fn input_tokens(tokens: Option<f64>) -> Verdict {
    assert(tokens != Some(0.0), "an unreported input count was published as zero")
}

/// Validate the usage coverage numerator.
pub fn covered(covered: f64, batches: f64) -> Verdict {
    assert(
        covered <= batches,
        &format!("{covered} batches reported usage but only {batches} were dispatched"),
    )
}

/// Determine which provider usage warnings count as evidence.
pub fn usage_warning(code: Option<&str>) -> bool {
    matches!(code, Some("usage-unreported" | "usage-malformed"))
}

/// Check that private input or provider data never reaches serialized diagnostic records.
pub fn privacy(encoded: &str, content: &str, failure: &str) -> Verdict {
    assert(
        !encoded.contains(content),
        "raw document content crossed the observation privacy boundary",
    )?;
    assert(
        !encoded.contains(failure),
        "a private provider value crossed the observation privacy boundary",
    )
}

/// Check distinctive serialized coordinates without sending the vector across the binding.
pub fn vector_privacy(encoded: &str, rendered: &str) -> Verdict {
    let leaked = rendered
        .lines()
        .any(|value| value.len() >= 8 && encoded.contains(value));
    assert(!leaked, "a raw vector value crossed the observation privacy boundary")
}

/// Confirm that a fresh scoped lookup reported no hit.
pub fn cold_cache(hits: f64) -> Verdict {
    assert(hits == 0.0, "the first call reported cache hits against an empty cache")
}

/// Confirm that the initial request was dispatched completely.
pub fn first_dispatch(sent: f64, count: f64) -> Verdict {
    assert(sent == count, "the first call did not send every input to the provider")
}

/// Verify the cache write count.
pub fn writes(written: f64, count: f64) -> Verdict {
    assert(
        written == count,
        &format!("the cache stored {written} entries for {count} inputs"),
    )
}

/// Verify a repeated request against an already populated cache.
pub fn warm_cache(hits: f64, dispatched: f64, count: f64) -> Verdict {
    assert(
        hits == count,
        "an identical repeat call did not hit the cache for every input",
    )?;
    assert(dispatched == 0.0, "a fully cached call still reached the provider")
}

/// Require balance in every close summary.
pub fn close_summary(settled: f64, unsettled: f64, active: f64, kind: &str) -> Verdict {
    assert(
        settled + unsettled == active,
        &format!("the close summary for \"{kind}\" does not balance against activeAtClose"),
    )
}

/// Check that every active embedding operation was interrupted on close.
pub fn closed(aborted: f64, active: f64) -> Verdict {
    assert(
        aborted == active,
        "a live embedding call survived close without being aborted",
    )
}

/// At least two physical attempts are required to test retry behavior.
pub fn attempts(count: f64) -> Verdict {
    assert(
        count >= 2.0,
        "the retry scenario spent a single attempt, so no retry was exercised",
    )
}

/// Verify generation registration separately from the mandatory embedding rejection.
pub fn providers(count: f64) -> Verdict {
    assert(count >= 1.0, "a generation-only runtime advertised no provider")
}

/// A generation-only registration must fail before dispatch.
pub fn missing_adapter(code: &str) -> Verdict {
    assert(
        code == crate::embedding::errors::ADAPTER_MISSING,
        &format!("a route with no embedding adapter reported \"{code}\" instead of EMBEDDING_ADAPTER_MISSING"),
    )
}

/// No attempt may have reached the generation-only fixture.
pub fn no_dispatch(count: f64) -> Verdict {
    assert(count == 0.0, "a generation-only runtime dispatched an embedding batch")
}

/// An embedding-only plugin still returns every vector.
pub fn plugin_vectors(actual: f64, expected: f64) -> Verdict {
    assert(
        actual == expected,
        "a runtime carrying only an embedding plugin did not produce a vector per input",
    )
}

/// The success fixture must have real output to check for leaks.
pub fn success_vectors(actual: f64, expected: f64) -> Verdict {
    assert(
        actual == expected,
        "the success scenario did not produce a vector per input",
    )
}

/// Require dispatch accounting even when there is no token usage.
pub fn dispatched(count: f64) -> Verdict {
    assert(count >= 1.0, "usage recorded no batch for work that was dispatched")
}

/// Attempt counters include the initial dispatch.
pub fn provider_attempts(count: f64) -> Verdict {
    assert(
        count >= 1.0,
        "usage recorded no provider attempt for work that was dispatched",
    )
}

/// An incompatible space must be rejected before dispatch.
pub fn incompatible(before: f64, after: f64) -> Verdict {
    assert(
        after == before,
        "an incompatible embedding space still reached the provider",
    )
}

/// The caller must have an in-flight request to exercise the close operation.
pub fn in_flight(count: f64) -> Verdict {
    assert(count >= 1.0, "the in-flight embedding call was not counted at close")
}

/// Compare counts before checking individual placements.
pub fn reordered(actual: f64, expected: f64) -> Verdict {
    assert(
        actual == expected,
        &format!("a reordered response yielded {actual} vectors for {expected} inputs"),
    )
}

/// Only selected and explicitly registered model generations may dispatch.
pub fn unexpected_model(primary: bool, alternate: bool) -> bool {
    !primary && !alternate
}

/// A successful embedding trace includes the enclosing call and its physical work.
pub fn trace(names: &[String]) -> Verdict {
    let found = |needle: &str| names.iter().any(|name| name == needle);
    assert(found("sdk.embedding.call"), "no logical embedding call was recorded")?;
    assert(found("sdk.embedding.batch"), "no physical batch was recorded")?;
    assert(found("sdk.provider.attempt"), "no provider attempt was recorded")
}

/// Failure text must never expose the fixture's secret.
pub fn failure(message: &str, private: &str) -> Verdict {
    super::embedding_case::Check::Private.verify(!message.contains(private))
}
