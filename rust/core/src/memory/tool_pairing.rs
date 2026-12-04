use std::collections::HashMap;
use std::fmt;

const ASSISTANT: u32 = 1;
const TOOL_SOURCE: u32 = 2;
const SKIP_ROW: u32 = u32::MAX;
const HAS_CALL: u8 = 1;
const ANSWERED: u8 = 2;
const SEEN: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidToolPairing;

impl fmt::Display for InvalidToolPairing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid history tool-pairing metadata")
    }
}

impl std::error::Error for InvalidToolPairing {}

struct Row<'words> {
    index: u32,
    flags: u32,
    source: u32,
    tool_blocks: &'words [[u32; 3]],
}

struct CallStates {
    dense: Vec<u8>,
    sparse: HashMap<u32, u8>,
}

impl CallStates {
    fn new(capacity: usize) -> Self {
        Self {
            dense: vec![0; capacity],
            sparse: HashMap::new(),
        }
    }

    fn has(&self, id: u32, flag: u8) -> bool {
        let state = self.dense.get(id as usize).or_else(|| self.sparse.get(&id));
        state.is_some_and(|state| state & flag != 0)
    }

    fn mark(&mut self, id: u32, flag: u8) {
        *self
            .dense
            .get_mut(id as usize)
            .unwrap_or_else(|| self.sparse.entry(id).or_default()) |= flag;
    }
}

/// Plan sparse corrections to a model-facing history of top-level tool calls and results.
///
/// A row is `[index, flags, source_id, length]` followed by `length` triples
/// `[kind, call_id, block_index]`. Flags indicate assistant role (bit 0) and a tool
/// source (bit 1). Block kinds are call (0) and result (1). Rows and blocks follow
/// their original order, and unrelated rows may be omitted.
///
/// Each output pair is `[index, block_index]`. An all-bits-set block index drops
/// the row. Any other block index adds a synthetic interruption after that row.
pub fn plan_history_tool_pairing(words: &[u32]) -> Result<Vec<u32>, InvalidToolPairing> {
    let mut rows = Vec::new();
    let mut calls = CallStates::new(words.len() / 3);
    let mut remaining = words;
    while !remaining.is_empty() {
        let (row, rest) = decode_row(remaining)?;
        if rows
            .last()
            .is_some_and(|previous: &Row<'_>| previous.index >= row.index)
        {
            return Err(InvalidToolPairing);
        }
        collect_answers(row.tool_blocks, &mut calls)?;
        rows.push(row);
        remaining = rest;
    }
    Ok(corrections(rows, &mut calls))
}

fn decode_row(words: &[u32]) -> Result<(Row<'_>, &[u32]), InvalidToolPairing> {
    let (&[index, flags, source, count], tail) = words.split_first_chunk::<4>().ok_or(InvalidToolPairing)?;
    if flags & !(ASSISTANT | TOOL_SOURCE) != 0 {
        return Err(InvalidToolPairing);
    }
    let count = usize::try_from(count).map_err(|_| InvalidToolPairing)?;
    let length = count.checked_mul(3).ok_or(InvalidToolPairing)?;
    let (blocks, remaining) = tail.split_at_checked(length).ok_or(InvalidToolPairing)?;
    let (tool_blocks, empty) = blocks.as_chunks::<3>();
    if !empty.is_empty() {
        return Err(InvalidToolPairing);
    }
    Ok((
        Row {
            index,
            flags,
            source,
            tool_blocks,
        },
        remaining,
    ))
}

fn collect_answers(blocks: &[[u32; 3]], calls: &mut CallStates) -> Result<(), InvalidToolPairing> {
    let mut last = None;
    for &[kind, id, block] in blocks {
        if block == SKIP_ROW || last.is_some_and(|previous| previous >= block) {
            return Err(InvalidToolPairing);
        }
        last = Some(block);
        match kind {
            0 => calls.mark(id, HAS_CALL),
            1 if calls.has(id, HAS_CALL) => calls.mark(id, ANSWERED),
            1 => {}
            _ => return Err(InvalidToolPairing),
        }
    }
    Ok(())
}

fn corrections(rows: Vec<Row<'_>>, calls: &mut CallStates) -> Vec<u32> {
    let mut plan = Vec::new();
    for row in rows {
        if row.flags & TOOL_SOURCE != 0 && !calls.has(row.source, SEEN) {
            plan.extend([row.index, SKIP_ROW]);
            continue;
        }
        if row.flags & ASSISTANT == 0 {
            continue;
        }
        for &[kind, id, block] in row.tool_blocks {
            if kind != 0 {
                continue;
            }
            calls.mark(id, SEEN);
            if !calls.has(id, ANSWERED) {
                plan.extend([row.index, block]);
            }
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::{InvalidToolPairing, SKIP_ROW, plan_history_tool_pairing};

    #[test]
    fn respects_both_pairing_passes_and_unanswered_duplicate_order() {
        let words = [
            0, 2, 1, 1, 1, 1, 0, // Orphan result before call.
            4, 1, 0, 3, 0, 1, 0, 0, 2, 2, 0, 2, 3, // Two unanswered calls sharing ID 2.
            8, 2, 1, 1, 1, 1, 0, // A later result answers ID 1.
            9, 2, 7, 1, 0, 3, 0, // Dropped row still establishes ID 3 for the first pass.
            10, 1, 0, 1, 0, 3, 0, 11, 2, 3, 1, 1, 3, 0,
        ];
        assert_eq!(
            plan_history_tool_pairing(&words),
            Ok(vec![0, SKIP_ROW, 4, 2, 4, 3, 9, SKIP_ROW])
        );
    }

    #[test]
    fn rejects_truncated_or_unordered_metadata() {
        assert_eq!(plan_history_tool_pairing(&[0, 1, 0, 1, 0, 1]), Err(InvalidToolPairing));
        assert_eq!(
            plan_history_tool_pairing(&[0, 1, 0, 0, 0, 1, 0, 0]),
            Err(InvalidToolPairing)
        );
    }

    #[test]
    fn preserves_sparse_call_handles_without_allocating_to_their_high_water_mark() {
        let id = u32::MAX;
        assert_eq!(
            plan_history_tool_pairing(&[0, 1, 0, 1, 0, id, 0, 1, 2, id, 1, 1, id, 0]),
            Ok(Vec::new())
        );
    }
}
