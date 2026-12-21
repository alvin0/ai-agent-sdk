use super::{AbortSignal, EmbeddingBatchPlanner, Host, Value, call, decode, effect_fault, fault};
use crate::embedding::default_token_estimate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::vec::IntoIter;

const MEASUREMENT_BATCH: u32 = 128;

#[derive(Clone, Copy, Serialize)]
#[serde(untagged)]
pub(super) enum Number {
    Finite(f64),
    Special(Special),
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(super) enum Special {
    NaN,
    Infinity,
    #[serde(rename = "-Infinity")]
    NegativeInfinity,
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if let Some(value) = value.as_f64() {
            return Ok(Self::Finite(value));
        }
        serde_json::from_value(value)
            .map(Self::Special)
            .map_err(serde::de::Error::custom)
    }
}

impl From<Number> for f64 {
    fn from(number: Number) -> Self {
        match number {
            Number::Finite(value) => value,
            Number::Special(Special::NaN) => Self::NAN,
            Number::Special(Special::Infinity) => Self::INFINITY,
            Number::Special(Special::NegativeInfinity) => Self::NEG_INFINITY,
        }
    }
}

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        if value.is_nan() {
            Self::Special(Special::NaN)
        } else if value == f64::INFINITY {
            Self::Special(Special::Infinity)
        } else if value == f64::NEG_INFINITY {
            Self::Special(Special::NegativeInfinity)
        } else {
            Self::Finite(value)
        }
    }
}

#[derive(Deserialize)]
struct Measurement {
    tokens: Number,
    bytes: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BatchPlan {
    pub(super) batch_index: u32,
    start: u32,
    end: u32,
    estimated_tokens: Number,
    bytes: f64,
}

pub(super) struct Plans {
    planner: EmbeddingBatchPlanner,
    count: u32,
    next: u32,
    start: u32,
    batch_index: u32,
    default_bytes: Option<IntoIter<u32>>,
    binary_measurements: bool,
}

impl Plans {
    pub(super) fn new(
        planner: EmbeddingBatchPlanner,
        count: u32,
        default_estimator: bool,
        binary_measurements: bool,
    ) -> Self {
        Self {
            planner,
            count,
            next: 0,
            start: 0,
            batch_index: 0,
            default_bytes: default_estimator.then(IntoIter::default),
            binary_measurements,
        }
    }

    pub(super) async fn next(
        &mut self,
        host: &impl Host,
        effects: &AbortSignal,
        (cancellation, in_flight): (&AbortSignal, bool),
    ) -> Result<Option<BatchPlan>, Value> {
        if in_flight
            && self.next < self.count
            && !cancellation.is_aborted()
            && self
                .default_bytes
                .as_ref()
                .is_some_and(|bytes| !bytes.as_slice().is_empty())
        {
            // Cached sizes must still let admitted adapters settle before the next batch is offered.
            call(host, "batchBoundary", Value::Null, effects).await?;
        }
        while self.next < self.count && !cancellation.is_aborted() {
            let measurement = self.measure(host, effects).await?;
            let closes = self.planner.offer(measurement.tokens.into(), measurement.bytes);
            let offered = self.next;
            self.next += 1;
            if closes {
                return Ok(Some(self.close(offered, true)));
            }
        }
        if self.start == self.next || cancellation.is_aborted() {
            return Ok(None);
        }
        // The last batch can consist entirely of the previous batch's lookahead.
        // Give the admitted adapter the same cancellation checkpoint as a pull
        // that had to ask the host to measure another item.
        if in_flight {
            call(host, "batchBoundary", Value::Null, effects).await?;
        }
        Ok(Some(self.close(self.next, false)))
    }

    async fn measure(&mut self, host: &impl Host, effects: &AbortSignal) -> Result<Measurement, Value> {
        let Some(default_bytes) = &mut self.default_bytes else {
            return decode(call(host, "measure", json!(self.next), effects).await?);
        };
        if default_bytes.as_slice().is_empty() {
            let count = (self.count - self.next).min(MEASUREMENT_BATCH);
            let end = self.next + count;
            let range = json!([self.next, end]);
            let bytes: Vec<u32> = if self.binary_measurements {
                let packet = host
                    .call_bytes_with("measureDefault", range, effects)
                    .await
                    .map_err(effect_fault)?;
                decode_measurements(&packet.ok_or_else(|| fault("missing default embedding measurement packet"))?)?
            } else {
                decode(call(host, "measureDefault", range, effects).await?)?
            };
            if u32::try_from(bytes.len()) != Ok(count) {
                return Err(fault("invalid default embedding measurement count"));
            }
            *default_bytes = bytes.into_iter();
        }
        let bytes = default_bytes
            .next()
            .map(f64::from)
            .ok_or_else(|| fault("missing default embedding measurement"))?;
        Ok(Measurement {
            tokens: default_token_estimate(bytes).into(),
            bytes,
        })
    }

    fn close(&mut self, end: u32, closed: bool) -> BatchPlan {
        let [tokens, bytes] = self.planner.totals(closed);
        let batch_index = self.batch_index;
        self.batch_index += 1;
        let start = std::mem::replace(&mut self.start, end);
        BatchPlan {
            batch_index,
            start,
            end,
            estimated_tokens: tokens.into(),
            bytes,
        }
    }
}

fn decode_measurements(packet: &[u8]) -> Result<Vec<u32>, Value> {
    let (words, remainder) = packet.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(fault("invalid default embedding measurement packet width"));
    }
    Ok(words.iter().copied().map(u32::from_le_bytes).collect())
}

#[cfg(test)]
mod tests {
    use super::decode_measurements;

    #[test]
    fn binary_measurements_preserve_words_and_reject_partial_records() {
        let words = [0_u32, 1, 128, 256, u32::MAX];
        let packet: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        for end in 0..=packet.len() {
            let decoded = decode_measurements(packet.get(..end).unwrap_or_default());
            if end % 4 == 0 {
                assert_eq!(decoded.as_deref().ok(), words.get(..end / 4));
            } else {
                assert!(decoded.is_err());
            }
        }
    }
}
