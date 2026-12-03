use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCompactionInput;

impl fmt::Display for InvalidCompactionInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid compaction tool blocks")
    }
}

impl std::error::Error for InvalidCompactionInput {}

#[derive(Clone, Copy)]
struct ToolBlock {
    message: usize,
    id: u32,
    is_result: bool,
}

fn decode_blocks(
    encoded: &[u32],
    messages: usize,
) -> Result<impl Iterator<Item = Result<ToolBlock, InvalidCompactionInput>> + Clone, InvalidCompactionInput> {
    let (blocks, remainder) = encoded.as_chunks::<3>();
    if !remainder.is_empty() {
        return Err(InvalidCompactionInput);
    }
    Ok(blocks.iter().map(move |&[message, id, kind]| {
        let message = usize::try_from(message).map_err(|_| InvalidCompactionInput)?;
        if message >= messages || kind > 1 {
            return Err(InvalidCompactionInput);
        }
        Ok(ToolBlock {
            message,
            id,
            is_result: kind == 1,
        })
    }))
}

/// Select the longest compactable prefix allowed by the retention target and tool pairing.
///
/// Each tool block contributes three integers: its zero-based message index, its interned
/// call ID, and its kind (0 for call, 1 for result). Blocks must be in surface order.
pub fn compactable_prefix_length(
    estimates: &[f64],
    tool_blocks: &[u32],
    retain_tokens: f64,
) -> Result<u32, InvalidCompactionInput> {
    let length = u32::try_from(estimates.len()).map_err(|_| InvalidCompactionInput)?;
    let blocks = decode_blocks(tool_blocks, estimates.len())?;
    if length < 2 {
        for block in blocks {
            block?;
        }
        return Ok(0);
    }
    let split = retention_split(estimates, retain_tokens);
    let balanced = balanced_prefix(blocks, estimates.len(), split)?;
    u32::try_from(balanced).map_err(|_| InvalidCompactionInput)
}

fn retention_split(estimates: &[f64], retain_tokens: f64) -> usize {
    let mut accumulated = 0.0;
    for (index, estimate) in estimates.iter().enumerate().rev() {
        accumulated += estimate;
        if accumulated >= retain_tokens {
            return index.clamp(1, estimates.len() - 1);
        }
    }
    1
}

fn balanced_prefix(
    blocks: impl Iterator<Item = Result<ToolBlock, InvalidCompactionInput>> + Clone,
    messages: usize,
    split: usize,
) -> Result<usize, InvalidCompactionInput> {
    let mut calls = HashMap::new();
    let mut has_result = false;
    for block in blocks.clone() {
        let block = block?;
        if block.is_result {
            has_result = true;
        } else {
            calls.insert(block.id, block.message);
        }
    }
    if !has_result {
        return Ok(split);
    }

    let boundary_count = messages.checked_add(1).ok_or(InvalidCompactionInput)?;
    let mut boundaries = vec![0_i32; boundary_count];
    for block in blocks {
        let block = block?;
        if !block.is_result {
            continue;
        }
        let Some(&call) = calls.get(&block.id) else {
            return Ok(0);
        };
        let start = call.min(block.message) + 1;
        let end = call.max(block.message) + 1;
        let opening = boundaries.get_mut(start).ok_or(InvalidCompactionInput)?;
        *opening = opening.wrapping_add(1);
        let closing = boundaries.get_mut(end).ok_or(InvalidCompactionInput)?;
        *closing = closing.wrapping_sub(1);
    }
    let mut crossing = 0_i64;
    let mut balanced = 0;
    for (index, count) in boundaries.into_iter().enumerate().take(split + 1) {
        crossing += i64::from(count);
        if crossing == 0 {
            balanced = index;
        }
    }
    Ok(balanced)
}

#[cfg(test)]
mod tests {
    use super::{InvalidCompactionInput, compactable_prefix_length};

    #[test]
    fn preserves_last_call_pairing_and_reversed_pairs() {
        let costs = [3.0; 5];
        let blocks = [0, 3, 0, 2, 3, 1, 3, 3, 0];
        assert_eq!(compactable_prefix_length(&costs, &blocks, 7.0), Ok(2));
        assert_eq!(compactable_prefix_length(&costs, &blocks, 1.0), Ok(4));
        assert_eq!(compactable_prefix_length(&costs, &[2, 3, 1], 1.0), Ok(0));
    }

    #[test]
    fn rejects_invalid_tool_block_protocol() {
        let costs = [3.0; 2];
        for blocks in [&[0, 2][..], &[2, 1, 0], &[0, 1, 2]] {
            assert_eq!(
                compactable_prefix_length(&costs, blocks, 1.0),
                Err(InvalidCompactionInput)
            );
        }
    }
}
