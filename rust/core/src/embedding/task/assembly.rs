use super::{AbortSignal, Host, Value, call, decode, fault, planner::Number};
use crate::embedding::usage::{EmbeddingUsageRollup, report};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct BatchResult {
    attempts: f64,
    indexes: Vec<u32>,
    pub(super) vectors: Vec<u32>,
}

#[derive(Deserialize)]
struct Usage {
    input: Option<Number>,
    total: Option<Number>,
}

#[derive(Clone, Copy, Serialize)]
struct VectorRef {
    batch: u32,
    position: u32,
}

pub(super) struct Assembly {
    input_count: u32,
    vector_runs: bool,
    vectors: Vec<Option<Option<VectorRef>>>,
    batches: BTreeMap<u32, BatchResult>,
}

impl Assembly {
    pub(super) fn new(input_count: u32, cached_indexes: Vec<u32>, vector_runs: bool) -> Result<Self, Value> {
        let mut vectors = vec![None; input_count as usize];
        for index in cached_indexes {
            let slot = vectors
                .get_mut(index as usize)
                .ok_or_else(|| fault("invalid cached embedding index"))?;
            *slot = Some(None);
        }
        Ok(Self {
            input_count,
            vector_runs,
            vectors,
            batches: BTreeMap::new(),
        })
    }

    pub(super) fn accept(&mut self, batch: u32, result: BatchResult) -> Result<(), Value> {
        for (position, &index) in (0u32..).zip(&result.vectors) {
            let slot = self
                .vectors
                .get_mut(index as usize)
                .ok_or_else(|| fault("invalid embedding vector index"))?;
            *slot = Some(Some(VectorRef { batch, position }));
        }
        self.batches.insert(batch, result);
        Ok(())
    }

    pub(super) async fn finish(self, host: &impl Host, effects: &AbortSignal) -> Result<Value, Value> {
        let batches = self.batches.keys().copied().collect::<Vec<_>>();
        let usage: Vec<Option<Usage>> = decode(call(host, "usage", json!(batches), effects).await?)?;
        if usage.len() != batches.len() {
            return Err(fault("invalid embedding usage count"));
        }

        let mut rollup = EmbeddingUsageRollup::new(f64::from(self.input_count));
        let mut warnings = Vec::new();
        for ((batch, evidence), usage) in self.batches.into_iter().zip(usage) {
            let (input, total, present) = usage.map_or((None, None, 0.0), |usage| (usage.input, usage.total, 1.0));
            let row = [evidence.attempts, counter(input), counter(total), present];
            let decision = rollup.offer_row(row);
            rollup.add_indexes(&evidence.indexes.iter().copied().map(f64::from).collect::<Vec<_>>());
            if decision != 0 {
                warnings.push(json!({ "batch": batch, "code": decision }));
            }
        }
        let vectors = self
            .vectors
            .into_iter()
            .enumerate()
            .map(|(index, vector)| {
                vector.ok_or_else(|| {
                    json!({
                        "embeddingFault": "missingVector", "itemIndexes": [index],
                        "code": crate::embedding::errors::RESPONSE_MALFORMED,
                        "message": "embedding call produced no vector for an input",
                    })
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let count = u32::try_from(batches.len()).map_err(|_| fault("invalid embedding batch count"))?;
        let report = report(&rollup, f64::from(count), f64::from(self.input_count));
        if !self.vector_runs {
            return Ok(json!({ "vectors": vectors, "batches": batches, "usage": report, "usageWarnings": warnings }));
        }
        let mut output = json!({ "batches": batches, "usage": report, "usageWarnings": warnings });
        if let Some(fields) = output.as_object_mut() {
            fields.insert("runs".into(), runs(&vectors));
        }
        Ok(output)
    }
}

fn counter(value: Option<Number>) -> f64 {
    value.map_or(f64::NEG_INFINITY, |value| {
        let value = f64::from(value);
        if value == f64::NEG_INFINITY { f64::NAN } else { value }
    })
}

// [count, batch, start] selects a consecutive range from an adapter batch.
// [count, start] selects a consecutive cached range. Never assume
// either the order of batch completion or the order of vectors in a batch.
fn runs(vectors: &[Option<VectorRef>]) -> Value {
    let mut ranges = Vec::new();
    let mut pending = vectors;
    while let Some((first, rest)) = pending.split_first() {
        let count = 1 + rest
            .iter()
            .enumerate()
            .take_while(|(index, other)| match (first, other) {
                (None, None) => true,
                (Some(start), Some(next)) => {
                    start.batch == next.batch
                        && next
                            .position
                            .checked_sub(start.position)
                            .is_some_and(|offset| offset as usize == 1 + index)
                }
                _ => false,
            })
            .count();
        ranges.push(match first {
            Some(reference) => json!([count, reference.batch, reference.position]),
            None => json!([count, vectors.len() - pending.len()]),
        });
        pending = pending.get(count..).unwrap_or_default();
    }
    Value::Array(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compresses_only_adjacent_positions_in_the_same_source() {
        let item = |batch, position| Some(VectorRef { batch, position });
        let values = [None, None, item(3, 2), item(3, 3), item(3, 0), item(4, 1), None];
        assert_eq!(runs(&values), json!([[2, 0], [2, 3, 2], [1, 3, 0], [1, 4, 1], [1, 6]]));
        assert_eq!(runs(&[]), json!([]));
    }
}
