use super::*;
use crate::io::{AbortSignal, executor::block_on, testing::ScriptedHost};
use crate::observability::companion::runtime_journal::Journal;
use std::{
    cell::Cell,
    hash::{BuildHasher, RandomState},
};

#[derive(Default)]
pub(super) struct CountingHasher {
    inner: RandomState,
    lookups: Cell<usize>,
}

impl BuildHasher for CountingHasher {
    type Hasher = <RandomState as BuildHasher>::Hasher;

    fn build_hasher(&self) -> Self::Hasher {
        self.lookups.set(self.lookups.get() + 1);
        self.inner.build_hasher()
    }
}

fn journal() -> serde_json::Result<Journal> {
    Journal::new(
        &json!({
            "rootDir": ".", "mode": "audit", "maxSegmentBytes": 1024, "maxRetainedBytes": 4096,
            "acknowledgedRetentionMs": 100, "syncIntervalMs": 100, "syncRecordCount": 16
        })
        .to_string(),
    )
}

#[test]
fn settling_a_receipt_does_not_scan_other_delivered_receipts() -> Result<(), Box<dyn std::error::Error>> {
    let journal = journal()?;
    let mut state = journal.0.borrow_mut();
    for id in 0..32 {
        let name = format!("seed-{id}");
        let claim = state
            .receipts
            .claim_batch(&json!({"batchId": name, "keys": ["expired"]}))?;
        let batch = state.receipts.batches.get_mut(&name).ok_or("missing seed receipt")?;
        assert_eq!(json!(batch.id), *field(&claim, "id"));
        batch.delivered = true;
    }

    state.payloads.insert("retained".into(), "{}".into());
    let claim = state
        .receipts
        .claim_batch(&json!({"batchId": "measured", "keys": ["retained"]}))?;
    assert!(!state.settle_batch(&json!({"batchId": "measured", "id": field(&claim, "id"), "success": true })));
    assert_eq!(state.receipts.batches.len(), 33);
    assert!(state.receipts.batches.values().all(|batch| batch.delivered));
    Ok(())
}

#[test]
fn reclamation_waits_for_every_batch_payload() -> Result<(), Box<dyn std::error::Error>> {
    let journal = journal()?;
    let mut state = journal.0.borrow_mut();
    state.payloads.insert("first".into(), "1".into());
    state.payloads.insert("last".into(), "2".into());
    let claim = state
        .receipts
        .claim_batch(&json!({"batchId": "one", "keys": ["first", "last"]}))?;
    let id = field(&claim, "id");
    assert!(!state.settle_batch(&json!({"batchId": "one", "id": id, "success": true})));
    state.payloads.remove("first");
    assert!(state.reclaim_batches().is_empty());
    state.payloads.remove("last");
    assert_eq!(json!(state.reclaim_batches()), json!([id]));
    assert!(state.receipts.batches.is_empty());
    Ok(())
}

#[test]
fn reexporting_a_retained_batch_uses_a_constant_number_of_receipt_lookups() -> Result<(), Box<dyn std::error::Error>> {
    let journal = journal()?;
    let claim = json!({"batchId": "retained", "payloadHash": "same", "keys": ["item"]});
    let id = {
        let mut state = journal.0.borrow_mut();
        state.payloads.insert("item".into(), "{}".into());
        let receipt = state.receipts.claim_batch(&claim)?;
        let id = field(&receipt, "id").clone();
        assert!(!state.settle_batch(&json!({"batchId": "retained", "id": id, "success": true})));
        id
    };
    let token = json!({"batchId": "retained", "id": id});
    for target_size in [1, 1024] {
        {
            let mut state = journal.0.borrow_mut();
            for index in state.receipts.batches.len()..target_size {
                let batch_id = format!("other-{index}");
                let receipt = state
                    .receipts
                    .claim_batch(&json!({"batchId": batch_id, "keys": ["item"]}))?;
                assert!(!state.settle_batch(&json!({
                    "batchId": batch_id, "id": field(&receipt, "id"), "success": true
                })));
            }
            state.receipts.batches.hasher().lookups.set(0);
        }
        assert_eq!(journal.decide("claimBatch", &claim)?, json!({"kind": "join", "id": id}));
        assert_eq!(journal.decide("waitBatch", &token)?, false);
        assert_eq!(journal.decide("leaveBatch", &token)?, false);
        let state = journal.0.borrow();
        assert_eq!(state.receipts.batches.hasher().lookups.get(), 3);
        assert_eq!(state.receipts.batches.len(), target_size);
    }
    Ok(())
}

#[test]
fn shutdown_releases_all_bookkeeping_even_when_segment_close_fails() -> Result<(), Box<dyn std::error::Error>> {
    for close_fails in [false, true] {
        let journal = journal()?;
        let root = json!("root");
        let host = ScriptedHost::default();
        let signal = AbortSignal::default();
        host.callback_results.borrow_mut().extend([
            Ok(json!("2026-12-04")),
            Ok(json!({"id": "segment-1", "pid": 1, "nonce": "abcd"})),
            Ok(json!("active.jsonl")),
        ]);
        block_on(journal.open(&host, &root, &signal))?;
        {
            let mut state = journal.0.borrow_mut();
            state.root = Some(root);
            state.unsynced = 1;
            state.payloads.insert("retained".into(), "{}".into());
            state.accepted.insert("retained".into());
            let staged = state.claim_stage(&json!({"key": "pending", "payloadJson": "{}"}))?;
            assert_eq!(field(&staged, "kind"), "write");
            state
                .receipts
                .claim_batch(&json!({"batchId": "retained", "keys": ["retained"]}))?;
        }
        journal.decide("beginClose", &Value::Null)?;
        let close = if close_fails {
            Err(HostError::Other("segment close failed".into()))
        } else {
            Ok(Value::Null)
        };
        host.callback_results
            .borrow_mut()
            .extend([Ok(Value::Null), Ok(Value::Null), close]);
        let result = block_on(journal.run(("close", &Value::Null), &host, &signal));
        assert_eq!(result.is_err(), close_fails);
        let state = journal.0.borrow();
        assert!(state.current.is_none());
        assert!(state.payloads.is_empty());
        assert!(state.receipts.pending.is_empty());
        assert!(state.receipts.batches.is_empty());
        assert!(state.accepted.is_empty());
    }
    Ok(())
}
