use super::{Action, HostValueId, PolicyId, Root, SlotId, Value, Wave};
use serde_json::{Value as Json, json};

#[test]
fn one_pipeline_expiry_drops_only_that_slots_pending_work() -> Result<(), Box<dyn std::error::Error>> {
    let first: SlotId = serde_json::from_value(json!(0))?;
    let second: SlotId = serde_json::from_value(json!(1))?;
    let args: HostValueId = serde_json::from_value(json!(0))?;
    for expired_first in [true, false] {
        let mut wave = Wave::new(false);
        wave.admit((first, args, None), (vec![PolicyId(0)], true))?;
        wave.admit((second, args, None), (vec![PolicyId(0)], false))?;
        let first_expiration = json!({"slot":0, "receipt":{"kind":"pipelineExpired"}});
        let mut receipts = vec![first_expiration, callback(1)];
        if !expired_first {
            receipts.reverse();
        }
        receipts.push(callback(0));
        assert!(wave.resume(serde_json::from_value(Json::Array(receipts))?)?.is_empty());
        assert!(wave.finished());
        assert!(!wave.pending_continuations());
        assert!(matches!(
            wave.take_roots()?.as_slice(),
            [(_, Root::PipelineTimedOut), (_, Root::Value(Value::Returned { .. }))]
        ));
    }
    Ok(())
}

fn body(slot: u32) -> Json {
    json!({"slot":slot,"receipt":{
        "kind":"body","invocation":1,"outcome":{"kind":"returned","result":{"value":slot}}
    }})
}

fn callback(slot: u32) -> Json {
    json!({"slot":slot,"receipt":{
        "kind":"callback","invocation":0,"value":{
            "kind":"returned","result":{"isError":false,"content":[],"value":slot}
        }
    }})
}

#[test]
fn ready_sibling_receipts_are_batched_without_reordering_the_final_results() -> Result<(), Box<dyn std::error::Error>> {
    for arrivals in [[0u32, 1], [1, 0]] {
        let slot = |id| serde_json::from_value::<SlotId>(json!(id));
        let args = |id| serde_json::from_value::<HostValueId>(json!(id));
        let receipts = |fixture: Vec<Json>| serde_json::from_value(Json::Array(fixture));
        let (mut wave, opened) = Wave::start([(slot(0)?, args(0)?), (slot(1)?, args(1)?)], &[PolicyId(0)], false)?;
        assert_eq!(opened.len(), 2);
        let dispatch = wave.resume(receipts(
            arrivals
                .into_iter()
                .map(|slot| json!({"slot":slot, "receipt":{"kind":"next", "invocation":0, "request":slot}}))
                .collect(),
        )?)?;
        let [first, second] = arrivals;
        let expected = (slot(first)?, slot(second)?);
        assert!(matches!(dispatch.as_slice(),
            [Action::Execute{slot: first, ..}, Action::Execute{slot: second, ..}]
            if (*first, *second) == expected));
        let actions = wave.resume(receipts(arrivals.iter().map(|&slot| body(slot)).collect())?)?;
        assert_eq!(actions.len(), 2);
        assert!(
            wave.resume(receipts(arrivals.iter().map(|&slot| callback(slot)).collect())?)?
                .is_empty()
        );
        let values = wave.take_roots()?;
        let expected = (slot(0)?, slot(1)?);
        assert!(matches!(values.as_slice(),
            [(first, Root::Value(Value::Returned { .. })), (second, Root::Value(Value::Returned { .. }))]
            if (*first, *second) == expected));
    }
    Ok(())
}
