use crate::typed_array::{typed_array_elements, unpack_f64_words};
use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::memory;
use napi::Env;
use napi::bindgen_prelude::{
    Float64Array, Float64ArraySlice, Function, Result, Uint32Array, Uint32ArraySlice, Utf16String,
};
use napi_derive::napi;
use std::cell::RefCell;

#[napi(ts_args_type = "remaining: number, rows: Float64Array, escapedLength: (index: number) => number")]
pub fn plan_memory_render(
    env: Env,
    remaining: f64,
    rows: Float64ArraySlice<'_>,
    escaped_length: Function<'_, u32, u32>,
) -> Result<Float64Array> {
    let rows = prepare_typed_array(&env, &rows)?;
    memory::MemoryRenderRows::from_layout(remaining, &rows)
        .map_err(binding_error)?
        .fit(|index| escaped_length.apply((), index))
        .map(Float64Array::from)
}

#[napi]
pub fn compaction_pressure_backoff(threshold: f64, before: f64, after: f64, non_compactable: f64) -> u32 {
    memory::compaction_pressure_backoff(threshold, before, after, non_compactable)
}

#[napi]
pub fn plan_compaction_prune(env: Env, max_chars: f64, lengths: Uint32ArraySlice<'_>) -> Result<Float64Array> {
    let lengths = prepare_typed_array(&env, &lengths)?;
    memory::plan_compaction_prune(max_chars, &lengths)
        .map(Float64Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn plan_compaction_replay(
    env: Env,
    max_chars: f64,
    remaining: f64,
    leaves: Float64ArraySlice<'_>,
) -> Result<Float64Array> {
    let leaves = prepare_typed_array(&env, &leaves)?;
    memory::plan_compaction_replay(max_chars, remaining, &leaves)
        .map(Float64Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn estimate_context_cost(env: Env, words: Float64ArraySlice<'_>) -> Result<Float64Array> {
    let words = prepare_typed_array(&env, &words)?;
    memory::estimate_context_cost(&words)
        .map(Float64Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn estimate_context_cost_packed(words: Utf16String, float64_words: bool) -> Result<Float64Array> {
    let result = if float64_words {
        let floats = unpack_f64_words(&words).ok_or_else(|| binding_error("expected packed context cost words"))?;
        memory::estimate_context_cost_words(floats)
    } else {
        memory::estimate_context_cost_words(words.iter().copied().map(f64::from))
    };
    result.map(Float64Array::from).map_err(binding_error)
}

#[napi]
pub fn estimate_context_cost_packed_header(
    body: Utf16String,
    system_length: f64,
    message_count: f64,
    schema_count: f64,
) -> Result<Float64Array> {
    let header = [system_length, message_count, schema_count];
    let words = header.into_iter().chain(body.iter().copied().map(f64::from));
    memory::estimate_context_cost_words(words)
        .map(Float64Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn estimate_context_cost_packed_sparse(
    body: Utf16String,
    system_length: f64,
    message_count: f64,
    schema_count: f64,
) -> Result<Float64Array> {
    let header = [system_length, message_count, schema_count];
    let words = header.into_iter().chain(sparse_context_words(&body)?);
    memory::estimate_context_cost_words(words)
        .map(Float64Array::from)
        .map_err(binding_error)
}

fn sparse_context_words(packed: &[u16]) -> Result<impl Iterator<Item = f64> + '_> {
    let invalid = || binding_error("expected sparse context cost words");
    let (&count, data) = packed.split_first().ok_or_else(invalid)?;
    let count = usize::from(count);
    let (encoded_offsets, rest) = data.split_at_checked(count * 2).ok_or_else(invalid)?;
    let (encoded_values, body) = rest.split_at_checked(count * 4).ok_or_else(invalid)?;
    let offsets = encoded_offsets
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[low, high]| usize::from(low) | (usize::from(high) << 16));
    let mut previous = None;
    for offset in offsets.clone() {
        if offset >= body.len() || previous.is_some_and(|prior| prior >= offset) {
            return Err(invalid());
        }
        previous = Some(offset);
    }
    let values = unpack_f64_words(encoded_values).ok_or_else(invalid)?;
    let mut patches = offsets.zip(values).peekable();
    Ok(body.iter().copied().enumerate().map(move |(index, word)| {
        patches
            .next_if(|&(offset, _)| offset == index)
            .map_or(f64::from(word), |(_, value)| value)
    }))
}

#[napi]
pub fn plan_history_tool_pairing(env: Env, words: Uint32ArraySlice<'_>) -> Result<Uint32Array> {
    let words = prepare_typed_array(&env, &words)?;
    memory::plan_history_tool_pairing(&words)
        .map(Uint32Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn plan_history_tool_pairing_text(words: Utf16String) -> Result<Uint32Array> {
    let words: Vec<u32> = words.iter().copied().map(u32::from).collect();
    memory::plan_history_tool_pairing(&words)
        .map(Uint32Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn resolve_compaction_budget(env: Env, present: u32, operands: Float64ArraySlice<'_>) -> Result<Float64Array> {
    let operands = prepare_typed_array(&env, &operands)?;
    memory::resolve_compaction_budget_packed(present, &operands)
        .map(|budget| Float64Array::from(budget.map_or_else(Vec::new, Vec::from)))
        .map_err(binding_error)
}

#[napi]
pub fn worth_compacting(saved: f64, cost: f64, turns: f64, token_cost: f64) -> bool {
    memory::worth_compacting(saved, cost, turns, token_cost)
}

#[napi]
pub fn project_history_replay_text(words: Utf16String) -> Result<Utf16String> {
    let indexes = replay_indexes(&words)?;
    let width = if indexes.iter().all(|index| u16::try_from(*index).is_ok()) {
        1u16
    } else {
        2u16
    };
    let mut reply = Vec::with_capacity(1 + indexes.len() * usize::from(width));
    reply.push(width);
    for index in indexes {
        let [lo, hi, upper_lo, upper_hi] = index.to_le_bytes();
        reply.push(u16::from_le_bytes([lo, hi]));
        if width == 2 {
            reply.push(u16::from_le_bytes([upper_lo, upper_hi]));
        }
    }
    Ok(Utf16String::from(reply))
}

fn replay_indexes(words: &Utf16String) -> Result<Vec<u32>> {
    if !words.len().is_multiple_of(4) {
        let compact = match words.as_ref() {
            [data @ .., 65535] => data,
            [data @ .., 0, 65534] if data.len() % 4 == 3 => data,
            _ => return Err(napi::Error::from_reason("Invalid history projection metadata")),
        };
        return ai_agent_sdk_core::history::replay::project_words(compact.iter().copied().map(f64::from))
            .map_err(binding_error);
    }
    let words =
        unpack_f64_words(words).ok_or_else(|| napi::Error::from_reason("Invalid history projection metadata"))?;
    ai_agent_sdk_core::history::replay::project_words(words).map_err(binding_error)
}

#[napi]
pub fn project_history_indexes(env: Env, entry_count: u32, codes: Uint32ArraySlice<'_>) -> Result<Uint32Array> {
    let codes = prepare_typed_array(&env, &codes)?;
    memory::project_history_indexes(entry_count, &codes)
        .map(Uint32Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn project_history_indexes_text(entry_count: u32, codes: Utf16String) -> Result<Uint32Array> {
    memory::project_history_indexes_words(entry_count, codes.iter().copied().map(u32::from))
        .map(Uint32Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn compactable_prefix_length(
    env: Env,
    estimates: Float64ArraySlice<'_>,
    tool_blocks: Uint32ArraySlice<'_>,
    retain_tokens: f64,
) -> Result<u32> {
    let estimates = typed_array_elements(&estimates)?;
    let tool_blocks = prepare_typed_array(&env, &tool_blocks)?;
    memory::compactable_prefix_with_estimates(estimates, &tool_blocks, retain_tokens, binding_error)
}

#[napi]
pub fn compactable_prefix_length_text(
    estimates: Float64ArraySlice<'_>,
    tool_blocks: Utf16String,
    retain_tokens: f64,
) -> Result<u32> {
    let estimates = typed_array_elements(&estimates)?;
    let tool_blocks: Vec<u32> = tool_blocks.iter().copied().map(u32::from).collect();
    memory::compactable_prefix_with_estimates(estimates, &tool_blocks, retain_tokens, binding_error)
}

#[napi]
pub struct MemoryCapacity {
    inner: RefCell<memory::MemoryCapacity>,
}

#[napi]
impl MemoryCapacity {
    #[napi(constructor)]
    pub fn new(max_items: f64, max_item_chars: f64, max_stored_chars: f64) -> Result<Self> {
        let inner = memory::MemoryCapacity::new(max_items, max_item_chars, max_stored_chars).map_err(binding_error)?;
        Ok(Self {
            inner: RefCell::new(inner),
        })
    }

    #[napi]
    pub fn next_id(&self) -> Result<f64> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.next_id())
    }

    #[napi]
    pub fn check(&self, existing_chars: f64, chars: f64, restoring: bool) -> Result<f64> {
        let inner = self.inner.try_borrow().map_err(binding_error)?;
        Ok(inner
            .check(existing_chars, chars, restoring)
            .unwrap_or_else(|error| error.code()))
    }

    #[napi]
    pub fn commit(&self, existing: bool, resulting_chars: f64, id: String) -> Result<f64> {
        self.commit_id(existing, resulting_chars, memory::MemoryId::Explicit(&id))
    }

    #[napi]
    pub fn commit_generated(&self, existing: bool, resulting_chars: f64, generated_id: f64) -> Result<f64> {
        self.commit_id(existing, resulting_chars, memory::MemoryId::Generated(generated_id))
    }

    fn commit_id(&self, existing: bool, resulting_chars: f64, id: memory::MemoryId<'_>) -> Result<f64> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .commit(existing, resulting_chars, id)
            .map_err(binding_error)
    }

    #[napi]
    pub fn restore(&self, existing_chars: f64, chars: f64, id: String) -> Result<f64> {
        let mut inner = self.inner.try_borrow_mut().map_err(binding_error)?;
        Ok(inner
            .restore(existing_chars, chars, &id)
            .unwrap_or_else(|error| error.code()))
    }

    #[napi]
    pub fn forget(&self, chars: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .forget(chars)
            .map_err(binding_error)
    }
}
