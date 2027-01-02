//! Plan one text-only prune while retaining the tool result's recorded metadata.
use super::{
    Fault, HistoryEvent,
    history_log::Write,
    history_surface::{Operation, Replacement, Sequence},
    message_id::message_id,
};
use crate::{js_json_utf16, memory::plan_compaction_prune, model::Message};
use serde_json::Value;

const MARKER: &str = "\n…[tool result pruned for context]…\n";

pub(super) fn prune(
    event: &HistoryEvent,
    sequence: Sequence,
    max: u64,
    compaction_id: &str,
) -> Result<Option<[Write<HistoryEvent>; 2]>, Fault> {
    let HistoryEvent::ToolResult {
        call_id,
        message,
        result,
        undefined_fields,
    } = event
    else {
        return Ok(None);
    };
    let widths = words(message).map(point_count).collect::<Result<Vec<_>, _>>()?;
    let Some(plan) = Plan::new(crate::run_engine::option_number(max), &widths)? else {
        return Ok(None);
    };
    let mut message = message.clone();
    let body = std::sync::Arc::make_mut(&mut message);
    rewrite(body, &plan)?;
    body.extra.insert(
        "id".into(),
        Value::String(message_id(compaction_id, &format!("pruned:{}", sequence.value()))),
    );
    Ok(Some([
        Write {
            event: HistoryEvent::CompactionPrune {
                call_id: call_id.clone(),
                original_seq: sequence.value(),
                chars_before: checked(plan.before)?,
                chars_after: checked(plan.after)?,
            },
            surface_op: Operation::default(),
        },
        Write {
            event: HistoryEvent::ToolResult {
                call_id: call_id.clone(),
                message,
                result: result.clone(),
                undefined_fields: undefined_fields.clone(),
            },
            surface_op: Operation::Replace(
                Replacement::explicit(vec![sequence]).map_err(|_| Fault::InvalidHistorySnapshot)?,
            ),
        },
    ]))
}

pub(crate) struct Plan {
    pub(crate) before: f64,
    pub(crate) after: f64,
    windows: Vec<[f64; 3]>,
}

impl Plan {
    pub(crate) fn new(max: f64, widths: &[u32]) -> Result<Option<Self>, Fault> {
        let windows = plan_compaction_prune(max, widths).map_err(|_| Fault::InvalidHistorySnapshot)?;
        let [before, after, rest @ ..] = windows.as_slice() else {
            return Ok(None);
        };
        let (items, []) = rest.as_chunks::<3>() else {
            return Err(Fault::InvalidHistorySnapshot);
        };
        Ok(Some(Self {
            before: *before,
            after: *after,
            windows: items.to_vec(),
        }))
    }

    pub(crate) fn cut(&self, index: usize, text: &str) -> Result<Option<String>, Fault> {
        let Some(&[kind, head, tail]) = self.windows.get(index) else {
            return Ok(None);
        };
        if kind == 0.0 {
            return Ok(None);
        }
        let points = point_widths(text);
        let head_units = points
            .iter()
            .take(usize::try_from(checked(head)?).map_err(|_| Fault::IdExhausted)?)
            .sum();
        let taken = js_json_utf16::truncate(text, head_units);
        if kind == 1.0 {
            return Ok(Some(taken));
        }
        let tail_units: usize = points
            .iter()
            .rev()
            .take(usize::try_from(checked(tail)?).map_err(|_| Fault::IdExhausted)?)
            .sum();
        let units = js_json_utf16::units(text);
        let tail = units
            .get(units.len().saturating_sub(tail_units)..)
            .ok_or(Fault::InvalidHistorySnapshot)?;
        Ok(Some(format!(
            "{taken}{MARKER}{}",
            js_json_utf16::from_units(tail.iter().copied())
        )))
    }
}

pub(crate) fn point_count(text: &str) -> Result<u32, Fault> {
    count(char::decode_utf16(js_json_utf16::units(text)).count())
}

fn words(message: &Message) -> impl Iterator<Item = &str> {
    message
        .content
        .iter()
        .filter(|block| block.kind == "tool-result")
        .filter_map(|block| block.fields.get("content").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_object)
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|item| item.get("text").and_then(Value::as_str))
}

fn point_widths(text: &str) -> Vec<usize> {
    char::decode_utf16(js_json_utf16::units(text))
        .map(|unit| unit.map_or(1, char::len_utf16))
        .collect()
}

fn rewrite(message: &mut Message, plan: &Plan) -> Result<(), Fault> {
    let fields = message
        .content
        .iter_mut()
        .filter(|block| block.kind == "tool-result")
        .filter_map(|block| block.fields.get_mut("content").and_then(Value::as_array_mut))
        .flatten()
        .filter_map(Value::as_object_mut)
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get_mut("text"));
    for (index, value) in fields.enumerate() {
        let text = value.as_str().ok_or(Fault::InvalidHistorySnapshot)?;
        if let Some(cut) = plan.cut(index, text)? {
            *value = Value::String(cut);
        }
    }
    Ok(())
}

fn count(value: usize) -> Result<u32, Fault> {
    u32::try_from(value).map_err(|_| Fault::IdExhausted)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "checks bounded whole character count"
)]
fn checked(value: f64) -> Result<u32, Fault> {
    if (0.0..=f64::from(u32::MAX)).contains(&value) && value.fract() == 0.0 {
        Ok(value as u32)
    } else {
        Err(Fault::InvalidHistorySnapshot)
    }
}
