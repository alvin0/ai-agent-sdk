//! Encoding at the JS boundary. Only detached metadata and numeric buffers reach this module.
mod input;
mod ledger;
mod output;

use crate::embedding::engine::{
    CacheFacts, Call, Counters, Effect, EmbeddingError, ProviderError, Receipt, VectorFacts,
};
use crate::js_json_utf16;

/// A single logical operation, owned by a native or WASM binding instance.
#[derive(Default)]
pub struct Flow(Option<Call>);

fn invalid() -> EmbeddingError {
    EmbeddingError::Configuration("invalid embedding facts".into())
}

impl Flow {
    /// Resume a standalone provider retry with detached facts.
    pub fn recover(&self, packet: &str) -> String {
        ledger::recover(packet)
    }

    /// Capture prepared model metadata and UTF-8 lengths.
    pub fn start(&mut self, packet: &str, bytes: &[u32]) -> String {
        match input::open(packet, bytes) {
            Ok(call) => {
                self.0 = Some(call);
                self.poll(false)
            }
            Err(error) => output::frame(Err(error), 0, 0, false),
        }
    }

    /// Request work after a pull or settlement.
    pub fn poll(&mut self, cancelled: bool) -> String {
        self.resume(Ok(Receipt::Poll { cancelled }))
    }

    /// Provide per-item token estimates.
    pub fn lengths(&mut self, estimates: &[f64]) -> String {
        self.resume(Ok(Receipt::Lengths(estimates.to_vec())))
    }

    /// Provide the measured planning prefix.
    pub fn measured(&mut self, estimates: &[f64]) -> String {
        self.resume(Ok(Receipt::Measured(estimates.to_vec())))
    }

    /// Supply cache metadata in input order.
    pub fn read(&mut self, spaces: &str, words: &[f64]) -> String {
        self.resume(read(spaces, words))
    }

    /// Supply vector metadata for a completed send.
    pub fn sent(&mut self, id: u32, words: &[f64]) -> String {
        self.resume(facts(words).map(|rows| Receipt::Sent(id, rows)))
    }

    /// Report one provider rejection without transferring the exception.
    pub fn failed(&mut self, id: u32, code: &str, words: &[f64]) -> String {
        let [delay, cancelled] = words else {
            return self.resume(Err(invalid()));
        };
        let mut failure = ProviderError::new(code, "");
        failure.retry_after_ms = Some(*delay);
        self.resume(Ok(Receipt::Failed {
            batch: id,
            failure,
            cancelled: *cancelled != 0.0,
        }))
    }

    /// Cancel an unstarted send while draining active batches.
    pub fn skip(&mut self, id: u32) -> String {
        self.resume(Ok(Receipt::Skipped(id)))
    }

    /// Validate detached facts outside a logical call.
    pub fn check(&self, words: &[f64]) -> String {
        match check(words) {
            Ok(()) => String::new(),
            Err(error) => output::fault(&error).to_string(),
        }
    }

    /// A callback failed outside provider retry.
    pub fn fault(&mut self, id: Option<u32>) -> String {
        self.resume(Ok(Receipt::Fault(id, invalid())))
    }

    /// Supply a jitter draw.
    pub fn drawn(&mut self, id: u32, draw: f64) -> String {
        self.resume(Ok(Receipt::Drawn(id, draw)))
    }

    /// Report elapsed timer time and cancellation.
    pub fn waited(&mut self, batch: u32, elapsed_ms: f64, cancelled: bool) -> String {
        self.resume(Ok(Receipt::Waited {
            batch,
            elapsed_ms,
            cancelled,
        }))
    }

    /// Acknowledge all writes for this ticket.
    pub fn written(&mut self, id: u32) -> String {
        self.resume(Ok(Receipt::Written(id)))
    }

    /// Supply counters after all providers and stores settled.
    pub fn usage(&mut self, words: &[f64]) -> String {
        let (rows, rest) = words.as_chunks::<5>();
        if !rest.is_empty() {
            return self.resume(Err(invalid()));
        }
        let usage = rows
            .iter()
            .map(|&[present, has_input, input, has_total, total]| {
                (present != 0.0).then_some(Counters {
                    input_tokens: (has_input != 0.0).then_some(input),
                    total_tokens: (has_total != 0.0).then_some(total),
                })
            })
            .collect();
        self.resume(Ok(Receipt::Usage(usage)))
    }

    fn resume(&mut self, receipt: Result<Receipt, EmbeddingError>) -> String {
        let Some(call) = &mut self.0 else {
            return output::frame(Err(invalid()), 0, 0, false);
        };
        let result = receipt.and_then(|r| call.resume(r));
        let terminal = matches!(result, Ok(Effect::Finish(_)) | Err(_));
        let packet = output::frame(result, call.cache_hits(), call.attempts(), call.has_capacity());
        if terminal {
            self.0 = None;
        }
        packet
    }
}

#[derive(serde::Deserialize)]
struct Reads {
    spaces: Vec<Option<String>>,
    cancelled: bool,
}

fn read(input: &str, words: &[f64]) -> Result<Receipt, EmbeddingError> {
    let Reads { spaces, cancelled } = js_json_utf16::from_host(input).map_err(|_| invalid())?;
    let rows = facts(words)?;
    if rows.len() != spaces.len() {
        return Err(invalid());
    }
    let rows = spaces
        .into_iter()
        .zip(rows)
        .map(|(s, vector)| s.map(|space| CacheFacts { space, vector }))
        .collect();
    Ok(Receipt::Read { rows, cancelled })
}

fn facts(words: &[f64]) -> Result<Vec<VectorFacts>, EmbeddingError> {
    let (rows, rest) = words.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(invalid());
    }
    rows.iter()
        .map(|&[index, width, invalid, truncated]| {
            Ok(VectorFacts {
                index,
                width: (width >= 0.0).then_some(width),
                invalid: (invalid >= 0.0)
                    .then(|| crate::embedding::engine::number(invalid))
                    .transpose()?,
                truncated: truncated == 1.0,
            })
        })
        .collect()
}

fn check(words: &[f64]) -> Result<(), EmbeddingError> {
    use crate::embedding::engine::{Truncation, indexes, number, vectors};
    let [present, width, reject, count, rest @ ..] = words else {
        return Err(invalid());
    };
    let length = usize::try_from(number(*count)?).map_err(|_| invalid())?;
    let (expected, rows) = rest.split_at_checked(length).ok_or_else(invalid)?;
    let rows = facts(rows)?;
    indexes(expected, &rows.iter().map(|row| row.index).collect::<Vec<_>>())?;
    let truncation = if *reject == 1.0 {
        Truncation::Reject
    } else {
        Truncation::Allow
    };
    vectors(&rows, (*present == 1.0).then_some(*width), truncation)?;
    Ok(())
}
