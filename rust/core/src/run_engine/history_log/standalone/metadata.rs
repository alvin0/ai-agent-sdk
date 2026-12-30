//! Validate standalone events against the staged journal before publishing any rows.
use super::super::identifiers::{Claims, HistoryIdentifiers, Kind};
use super::{HistoryEvent, HistoryLog, HistoryWrite, Operation, WireFault, Write};
use crate::{
    history::{
        self, HistoryIndex,
        admission::{self, Fields, Violation},
        index_codes,
    },
    model::{Message, UsageCounters},
    run_engine::{CompactionStatus, EndRecord, Fault, SummaryRecord, agent::Usage},
};
use serde_json::Value;
use std::collections::HashSet;

impl HistoryWrite {
    /// Append an event. The entire batch is checked at admission, including lifecycle order and visible targets.
    pub fn new(event: HistoryEvent<u64, Usage>) -> Self {
        Self::event(event.convert(
            |n| serde_json::Number::from(n).as_f64().unwrap_or(f64::INFINITY),
            Into::into,
        ))
    }
}

type Check = Result<(), WireFault>;

fn invalid(message: String) -> WireFault {
    WireFault::Run(Fault::InvalidHistoryContent { message })
}

fn reference(event: &HistoryEvent) -> Option<(&str, u32)> {
    match event {
        HistoryEvent::CompactionStart { compaction_id, .. } => Some((compaction_id, index_codes::START)),
        HistoryEvent::CompactionSummary(record) => Some((&record.compaction_id, index_codes::SUMMARY)),
        HistoryEvent::CompactionEnd(record) => Some((&record.compaction_id, index_codes::END)),
        _ => None,
    }
}

pub(super) struct Admission<'a> {
    identifiers: &'a HistoryIdentifiers,
    pub(super) claims: Claims,
    records: HistoryIndex,
    summaries: bool,
}

impl<'a> Admission<'a> {
    pub(super) fn new(journal: &'a HistoryLog, writes: &[Write<HistoryEvent>]) -> Self {
        let mut records = HistoryIndex::default();
        let summaries = writes
            .iter()
            .any(|w| matches!(w.event, HistoryEvent::CompactionSummary(_)));
        if writes.iter().any(|w| reference(&w.event).is_some()) {
            for (id, action) in journal.views().filter_map(|row| reference(&row.event)) {
                records.record_compaction(&key(id), action);
            }
        }
        if summaries {
            for row in journal.surface() {
                records.record_message(row.seq.value());
            }
        }
        Self {
            records,
            summaries,
            identifiers: &journal.identifiers,
            claims: Claims::default(),
        }
    }

    pub(super) fn check(&mut self, write: &Write<HistoryEvent>, seq: u32) -> Check {
        let event = &write.event;
        let row = Row {
            seq,
            kind: event.kind(),
        };
        if let Some((id, action)) = reference(event) {
            row.nonempty("compactionId", id)?;
            let units = key(id);
            match admission::guard(self.records.compaction_guard(&units, action)) {
                Some(Violation::Duplicate(prefix)) => return Err(invalid(format!("{prefix}{id}'"))),
                Some(Violation::Field(message)) => return Err(row.fault(message)),
                None => {}
            }
            row.checkpoint(event, &self.records)?;
            self.records.record_compaction(&units, action);
        } else {
            self.claims(event, &row)?;
            row.content(event)?;
        }
        if self.summaries && event.message().is_some() {
            self.publish(seq, &write.surface_op);
        }
        Ok(())
    }

    fn claims(&mut self, event: &HistoryEvent, row: &Row) -> Check {
        match event {
            HistoryEvent::ToolCall { call_id, .. } => {
                row.nonempty("callId", call_id)?;
                self.identifiers
                    .record(&mut self.claims, Kind::ToolCallEvent, call_id)
                    .map_err(invalid)?;
            }
            HistoryEvent::ToolResult { call_id, .. } => row.nonempty("callId", call_id)?,
            _ => {}
        }
        if let Some(message) = event.message() {
            use crate::io::bridge::policy::Fault;
            let path = format!("history entry {} {}.message", row.seq, row.kind);
            history::content::validate_stored(message, &path, &mut |kind, id| {
                let kind = Kind::from_claim(kind).ok_or_else(|| Fault::new("TypeError", "unknown history ID"))?;
                self.identifiers
                    .record(&mut self.claims, kind, id)
                    .map_err(|message| Fault::new("TypeError", message))
            })
            .map_err(|e| invalid(e.message))?;
        }
        Ok(())
    }

    fn publish(&mut self, seq: u32, op: &Operation) {
        if let Operation::Replace(range) = op {
            if let Some(targets) = &range.targets {
                self.records.remove_positions(targets.iter().map(|seq| seq.value()));
            } else {
                self.records.remove_range(range.from.value(), range.to.value());
            }
        }
        self.records.record_message(seq);
    }
}

fn key(id: &str) -> Vec<u16> {
    id.encode_utf16().collect()
}

struct Row {
    seq: u32,
    kind: &'static str,
}

impl Row {
    fn fault(&self, message: &str) -> WireFault {
        invalid(format!("history entry {} {}{message}", self.seq, self.kind))
    }

    fn nonempty(&self, field: &str, text: &str) -> Check {
        if crate::provider_http::policy::js_trim(text).is_empty() {
            return Err(self.fault(&format!(".{field} must be a non-empty string")));
        }
        Ok(())
    }

    fn checkpoint(&self, event: &HistoryEvent, index: &HistoryIndex) -> Check {
        match event {
            HistoryEvent::CompactionStart { at, .. } => self.timestamp(at),
            HistoryEvent::CompactionSummary(record) => self.summary(record, index),
            HistoryEvent::CompactionEnd(record) => self.end(record, index),
            _ => Ok(()),
        }
    }

    fn timestamp(&self, at: &str) -> Check {
        history::storage::check_date(".at", Some(at), |text| {
            Ok(crate::accounting::terminal::format::timestamp(text))
        })
        .map_err(|e| self.fault(&e.message))
    }

    fn summary(&self, record: &SummaryRecord<f64, UsageCounters>, index: &HistoryIndex) -> Check {
        self.nonempty("summary", &record.summary)?;
        let positions = &record.shadowed_seqs;
        let mut seen = HashSet::new();
        if positions.is_empty()
            || positions
                .iter()
                .any(|&n| !history::replacement::target(f64::from(n), f64::from(self.seq)) || !seen.insert(n))
        {
            return Err(self.fault(admission::SHADOWED));
        }
        if let Some(n) = index.missing_message(positions) {
            return Err(self.fault(&format!("{}{n}", admission::INVISIBLE)));
        }
        let mut facts = vec![
            record.estimated_tokens_before,
            record.estimated_tokens_after,
            width(&record.provider),
            width(&record.model),
        ];
        facts.extend(usage(record.usage.as_deref()));
        self.validate(Fields::Summary, 5, &facts)
    }

    fn end(&self, record: &EndRecord<f64>, index: &HistoryIndex) -> Check {
        self.timestamp(&record.at)?;
        let code = history::validate_history_end_fields(
            record.threshold_tokens.unwrap_or(ABSENT),
            record.estimated_non_compactable_tokens.unwrap_or(ABSENT),
            flag(record.backoff_reason.is_some()),
            record.cooldown_steps.map_or(ABSENT, f64::from),
        );
        self.diagnostic(Fields::End, code)?;
        let flags = match record.status {
            CompactionStatus::Completed => admission::completed(record.error.is_some()),
            CompactionStatus::Failed => {
                self.nonempty("error", record.error.as_deref().unwrap_or_default())?;
                admission::failed(
                    record.backoff_reason.is_some()
                        || record.threshold_tokens.is_some()
                        || record.estimated_non_compactable_tokens.is_some(),
                )
            }
        };
        let code = index.compaction_outcome(&key(&record.compaction_id), flags);
        admission::outcome(code).map_or(Ok(()), |suffix| Err(self.fault(suffix)))
    }

    fn content(&self, event: &HistoryEvent) -> Check {
        match event {
            HistoryEvent::Assistant {
                interrupted,
                usage: tokens,
                omitted_images,
                ..
            } => {
                let mut facts = vec![match interrupted {
                    None => 0.,
                    Some(true) => 1.,
                    Some(false) => 2.,
                }];
                facts.extend(usage(tokens.as_deref()));
                facts.push(omitted_images.map_or(ABSENT, f64::from));
                self.validate(Fields::Assistant, 1, &facts)
            }
            HistoryEvent::ToolCall { name, .. } => {
                self.diagnostic(Fields::Call, admission::call(false, width(name), true))
            }
            HistoryEvent::ToolResult {
                call_id,
                message,
                result,
                ..
            } => {
                self.reply(call_id, message)?;
                result.validate().map_err(WireFault::Run)
            }
            HistoryEvent::CompactionPrune {
                call_id,
                original_seq,
                chars_before,
                chars_after,
            } => {
                self.nonempty("callId", call_id)?;
                self.diagnostic(
                    Fields::Prune,
                    history::validate_history_prune_fields(
                        f64::from(*original_seq),
                        f64::from(self.seq),
                        f64::from(*chars_before),
                        f64::from(*chars_after),
                    ),
                )
            }
            _ => Ok(()),
        }
    }

    fn reply(&self, id: &str, message: &Message) -> Check {
        let source = message.extra.get("source");
        let text = |key: &str| source?.get(key)?.as_str();
        let block = message.content.first();
        let reply = admission::Reply {
            source_matches: text("kind") == Some("tool") && text("callId") == Some(id),
            user_role: message.role == "user",
            count: flag(message.content.len() == 1),
            result_block: block.is_some_and(|b| b.kind == "tool-result"),
            call_matches: block.and_then(|b| b.fields.get("toolCallId")).and_then(Value::as_str) == Some(id),
        };
        self.diagnostic(Fields::Result, reply.code())
    }

    fn validate(&self, fields: Fields, phase: u32, facts: &[f64]) -> Check {
        let code = history::validate_history_metadata(phase, facts).map_err(|e| invalid(e.to_string()))?;
        self.diagnostic(fields, code)
    }

    fn diagnostic(&self, fields: Fields, code: u32) -> Check {
        let prefix = if matches!(fields, Fields::Result) {
            ".message"
        } else {
            ""
        };
        if let Some(message) = fields.diagnostic(code) {
            return Err(self.fault(&format!("{prefix}{message}")));
        }
        Ok(())
    }
}

const ABSENT: f64 = f64::NEG_INFINITY;
fn flag(value: bool) -> f64 {
    f64::from(u8::from(value))
}
fn width(text: &str) -> f64 {
    flag(!crate::provider_http::policy::js_trim(text).is_empty())
}

fn usage(raw: Option<&UsageCounters>) -> [f64; 7] {
    let Some(row) = raw else { return [0.; 7] };
    let count = |v: &Option<Value>| v.as_ref().map_or(ABSENT, |n| n.as_f64().unwrap_or(f64::NAN));
    [
        1.,
        count(&row.input_tokens),
        count(&row.output_tokens),
        count(&row.total_tokens),
        count(&row.cache_read_tokens),
        count(&row.cache_write_tokens),
        count(&row.reasoning_tokens),
    ]
}
