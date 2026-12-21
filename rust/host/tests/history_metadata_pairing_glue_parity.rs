use ai_agent_sdk::core::{
    history::validate_history_metadata,
    memory::{compactable_prefix_length, estimate_context_cost, plan_history_tool_pairing},
};
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
struct Metadata {
    phase: u32,
    facts: Vec<Option<f64>>,
    code: u32,
}

#[test]
fn replays_typescript_history_event_metadata() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Metadata> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/history/event-metadata-glue.json"
    ))?;
    for row in rows {
        let facts: Vec<_> = row
            .facts
            .into_iter()
            .map(|fact| fact.unwrap_or(f64::NEG_INFINITY))
            .collect();
        assert_eq!(validate_history_metadata(row.phase, &facts)?, row.code);
    }
    Ok(())
}

#[derive(Deserialize)]
struct Pairing {
    input: Vec<Value>,
    pairing: Vec<u32>,
    prefixes: Vec<Vec<u32>>,
}

#[test]
fn replays_typescript_pairing_and_compaction_prefixes() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Pairing> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/history/tool-pairing-glue.json"
    ))?;
    for row in rows {
        plan_history_tool_pairing(&row.pairing)?;
        let blocks = tool_blocks(&row.pairing)?;
        let costs = row.input.iter().map(cost).collect::<Result<Vec<_>, _>>()?;
        for (retain, expected) in [1.0, 15.0, 99.0].into_iter().zip(row.prefixes) {
            assert_eq!(
                compactable_prefix_length(&costs, &blocks, retain)?,
                u32::try_from(expected.len())?
            );
        }
    }
    Ok(())
}

fn tool_blocks(mut pairing: &[u32]) -> Result<Vec<u32>, Box<dyn Error>> {
    let mut blocks = Vec::new();
    while let Some((&[row, _, _, count], remaining)) = pairing.split_first_chunk::<4>() {
        let width = usize::try_from(count)?.checked_mul(3).ok_or("tool-pairing width")?;
        let (pairs, next) = remaining.split_at_checked(width).ok_or("tool-pairing row")?;
        for &[kind, id, _] in pairs.as_chunks::<3>().0 {
            blocks.extend([row, id, kind]);
        }
        pairing = next;
    }
    Ok(blocks)
}

fn cost(message: &Value) -> Result<f64, Box<dyn Error>> {
    let block = message
        .pointer("/content/0/type")
        .and_then(Value::as_str)
        .ok_or("fixture block")?;
    let mut program = vec![0.0, 1.0, 0.0];
    match block {
        "tool-call" => program.extend([7.0, 4.0, 2.0]),
        "tool-result" => program.extend([1.0, 2.0]),
        _ => program.extend([3.0, 7.0]),
    }
    program.push(2.0);
    estimate_context_cost(&program)?
        .get(1)
        .copied()
        .ok_or_else(|| "fixture cost".into())
}
