//! Measure the Rust transcript against the model request descriptor's fixed fields.
use super::{Fault, Messages, ModelFailure, ModelStage};
use serde::Deserialize;

const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
const DEFAULT_REQUEST_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Limit {
    bytes: Option<u64>,
    // These sizes include the two brackets of an empty messages array.
    standard: u64,
    process: u64,
    final_answer: u64,
    forced_final: u64,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CatalogWidth {
    with_one_tool: Limit,
    fixed: Width,
    by_slot: Vec<Width>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Width {
    count: u32,
    bytes: u64,
}

impl CatalogWidth {
    pub(super) fn selected(self, empty: Limit, slots: &[u32]) -> Result<Limit, Fault> {
        if !empty.same_limit(&self.with_one_tool) || !self.with_one_tool.valid() {
            return Err(Fault::InvalidConfig);
        }
        let total = slots.iter().try_fold(self.fixed, |total, &slot| {
            let index = usize::try_from(slot).map_err(|_| Fault::InvalidConfig)?;
            let selected = self.by_slot.get(index).ok_or(Fault::InvalidConfig)?;
            Ok::<_, Fault>(Width {
                count: total.count.checked_add(selected.count).ok_or(Fault::InvalidConfig)?,
                bytes: total.bytes.checked_add(selected.bytes).ok_or(Fault::InvalidConfig)?,
            })
        })?;
        if total.count == 0 {
            return Ok(empty);
        }
        // The host template includes one empty object and no separators.
        let tool_bytes = total
            .bytes
            .checked_add(u64::from(total.count - 1))
            .and_then(|width| width.checked_sub(2))
            .ok_or(Fault::InvalidConfig)?;
        self.with_one_tool.add_bytes(tool_bytes)
    }
}

impl Limit {
    pub(super) fn measure<E>(maximum: u32, width: impl Fn(ModelStage) -> Result<u64, E>) -> Result<Self, E> {
        Ok(Self {
            bytes: Some(maximum.into()),
            standard: width(ModelStage::Standard)?,
            process: width(ModelStage::Process)?,
            final_answer: width(ModelStage::Final)?,
            forced_final: width(ModelStage::ForcedFinal)?,
        })
    }

    fn add_bytes(self, bytes: u64) -> Result<Self, Fault> {
        let add = |size: u64| size.checked_add(bytes).ok_or(Fault::InvalidConfig);
        let output = Self {
            bytes: self.bytes,
            standard: add(self.standard)?,
            process: add(self.process)?,
            final_answer: add(self.final_answer)?,
            forced_final: add(self.forced_final)?,
        };
        if !output.valid() {
            return Err(Fault::InvalidConfig);
        }
        Ok(output)
    }

    pub(super) fn same_limit(&self, current: &Self) -> bool {
        self.bytes == current.bytes
    }

    pub(super) fn valid(&self) -> bool {
        [self.standard, self.process, self.final_answer, self.forced_final]
            .into_iter()
            .chain(self.bytes)
            .all(|bytes| (1..=MAX_SAFE_INTEGER).contains(&bytes))
    }

    pub(super) fn check(&self, stage: ModelStage, messages: &Messages) -> Result<Option<ModelFailure>, Fault> {
        let fixed = match stage {
            ModelStage::Standard => self.standard,
            ModelStage::Process => self.process,
            ModelStage::Final => self.final_answer,
            ModelStage::ForcedFinal => self.forced_final,
        };
        let limit = self.bytes.unwrap_or(DEFAULT_REQUEST_BYTES);
        if fixed > limit {
            return Ok(Some(oversized(limit)));
        }
        Ok((!messages.fits_request(limit - fixed)?).then(|| oversized(limit)))
    }
}

fn oversized(limit: u64) -> ModelFailure {
    ModelFailure::local(
        "MODEL_REQUEST_TOO_LARGE",
        format!("model request exceeds the {limit}-byte limit"),
    )
}

#[cfg(test)]
mod tests {
    use super::{CatalogWidth, Limit, Messages, ModelStage};
    use crate::model::Message;
    use crate::run_engine::wire;
    use serde_json::json;

    #[test]
    fn selects_schema_fields_and_commas_only_for_visible_slots() -> Result<(), Box<dyn std::error::Error>> {
        let base = json!({"bytes": 700, "standard": 50, "process": 51, "finalAnswer": 60, "forcedFinal": 61});
        let widths = json!({
            "withOneTool": {"bytes": 700, "standard": 63, "process": 64, "finalAnswer": 75, "forcedFinal": 74},
            "fixed": {"count": 1, "bytes": 30},
            "bySlot": [{"count": 1, "bytes": 900}, {"count": 2, "bytes": 125}],
        });
        let expected = 63 + 30 + 125 + 2 - 2;
        let exact = serde_json::from_value::<CatalogWidth>(widths.clone())?
            .selected(serde_json::from_value(base.clone())?, &[1])?;
        assert_eq!(exact.standard, expected);
        assert!(exact.check(ModelStage::Standard, &Messages::default())?.is_none());
        let all = serde_json::from_value::<CatalogWidth>(widths)?.selected(serde_json::from_value(base)?, &[0, 1])?;
        assert!(all.check(ModelStage::Standard, &Messages::default())?.is_some());
        Ok(())
    }

    #[test]
    fn message_width_counts_commas_and_ecmascript_string_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let objects = json!([
            {"role": "user", "content": [{"type": "text", "text": "🧪"}]},
            {"role": "assistant", "content": [{"type": "text", "text": "Checked."}]},
        ]);
        let input: Vec<std::sync::Arc<Message>> = serde_json::from_value(objects)?;
        let input = Messages::from(input);
        let width = wire::encode(&input)?.len();
        for skipped in [0, 1] {
            let bytes = u64::try_from(width + 50 - 2 - skipped)?;
            let limit = Limit {
                bytes: Some(bytes),
                standard: 50,
                process: 50,
                final_answer: 50,
                forced_final: 50,
            };
            assert!(limit.valid());
            let failure = limit.check(ModelStage::Standard, &input)?;
            assert_eq!(failure.is_some(), skipped == 1);
        }
        Ok(())
    }

    #[test]
    fn admission_tracks_prompt_changes_and_pinned_projections() -> Result<(), Box<dyn std::error::Error>> {
        let row = |text| {
            serde_json::from_value::<std::sync::Arc<Message>>(json!({
                "role":"user", "content":[{"type":"text", "text":text}]
            }))
        };
        let mut history = Messages::from(vec![row("one")?]);
        let first = history.clone().with_prompt(Some(&row("brief")?));
        let mut limit = Limit {
            bytes: None,
            standard: 50,
            process: 50,
            final_answer: 50,
            forced_final: 50,
        };
        // The fixed request already accounts for the two array delimiters.
        let exact = u64::try_from(wire::encode(&first)?.len())? + limit.standard - 2;
        limit.bytes = Some(exact);
        assert!(limit.check(ModelStage::Standard, &first)?.is_none());
        let longer = history.clone().with_prompt(Some(&row("brief🦋")?));
        assert!(limit.check(ModelStage::Standard, &longer)?.is_some());
        history.push(row("a longer message")?);
        assert!(limit.check(ModelStage::Standard, &history)?.is_some());
        history.truncate(1);
        assert!(limit.check(ModelStage::Standard, &history)?.is_none());
        limit.bytes = Some(exact - 1);
        assert!(limit.check(ModelStage::Standard, &first)?.is_some());
        Ok(())
    }
}
