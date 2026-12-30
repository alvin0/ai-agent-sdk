//! Typed events already contain closed trigger and status enums. Their claim and check order
//! follows the same admission path as a live entry in the binding.
use super::{Admission, Check, HistoryEvent, Kind, Row, WireFault, invalid, key, reference};
use crate::history::{
    self,
    admission::{
        self, Violation,
        ordered::{Entry, Record, Terminal},
    },
};
use crate::run_engine::CompactionStatus;

pub(super) struct Typed<'a, 'store> {
    pub(super) event: &'a HistoryEvent,
    pub(super) row: Row,
    pub(super) state: &'a mut Admission<'store>,
}

fn bad_entry() -> WireFault {
    invalid("invalid history event".into())
}

impl<'a> Entry for Typed<'a, '_> {
    type Error = WireFault;
    type Id = &'a str;

    fn message(&mut self) -> Check {
        use crate::io::bridge::policy::Fault;
        let message = self.event.message().ok_or_else(bad_entry)?;
        let path = format!("history entry {} {}.message", self.row.seq, self.row.kind);
        history::content::validate_stored(message, &path, &mut |kind, id| {
            let kind = Kind::from_claim(kind).ok_or_else(|| Fault::new("TypeError", "unknown history ID"))?;
            self.state
                .identifiers
                .record(&mut self.state.claims, kind, id)
                .map_err(|message| Fault::new("TypeError", message))
        })
        .map_err(|e| invalid(e.message))
    }

    fn call_id(&self) -> Result<Self::Id, WireFault> {
        let id = match self.event {
            HistoryEvent::ToolCall { call_id, .. }
            | HistoryEvent::ToolResult { call_id, .. }
            | HistoryEvent::CompactionPrune { call_id, .. } => call_id,
            _ => return Err(bad_entry()),
        };
        self.row.nonempty("callId", id)?;
        Ok(id)
    }

    fn check(&mut self, record: Record<Self::Id>) -> Check {
        match (record, self.event) {
            (Record::Call(id), event) => {
                self.state
                    .identifiers
                    .record(&mut self.state.claims, Kind::ToolCallEvent, id)
                    .map_err(invalid)?;
                self.row.content(event)
            }
            (Record::Result(id), HistoryEvent::ToolResult { message, result, .. }) => {
                self.row.reply(id, message)?;
                result.validate().map_err(WireFault::Run)
            }
            (Record::Assistant | Record::Prune, event) => self.row.content(event),
            (Record::Summary, HistoryEvent::CompactionSummary(data)) => self.row.summary(data, &self.state.records),
            (Record::End, HistoryEvent::CompactionEnd(data)) => self.row.end(data),
            _ => Err(bad_entry()),
        }
    }

    fn guard(&self, action: u32) -> Result<Self::Id, WireFault> {
        let (id, _) = reference(self.event).ok_or_else(bad_entry)?;
        self.row.nonempty("compactionId", id)?;
        match admission::guard(self.state.records.compaction_guard(&key(id), action)) {
            Some(Violation::Duplicate(prefix)) => Err(invalid(format!("{prefix}{id}'"))),
            Some(Violation::Field(message)) => Err(self.row.fault(message)),
            None => Ok(id),
        }
    }

    fn timestamp(&self) -> Check {
        let at = match self.event {
            HistoryEvent::CompactionStart { at, .. } => at,
            HistoryEvent::CompactionEnd(data) => &data.at,
            _ => return Err(bad_entry()),
        };
        self.row.timestamp(at)
    }

    fn record(&mut self, id: Self::Id, action: u32) -> Check {
        self.state.records.record_compaction(&key(id), action);
        Ok(())
    }

    fn terminal(&self) -> Result<Terminal, WireFault> {
        let HistoryEvent::CompactionEnd(record) = self.event else {
            return Err(bad_entry());
        };
        Ok(match record.status {
            CompactionStatus::Completed => Terminal::Completed {
                error: record.error.is_some(),
            },
            CompactionStatus::Failed => {
                self.row
                    .nonempty("error", record.error.as_deref().unwrap_or_default())?;
                Terminal::Failed {
                    completed_metrics: record.backoff_reason.is_some()
                        || record.threshold_tokens.is_some()
                        || record.estimated_non_compactable_tokens.is_some(),
                }
            }
        })
    }

    fn finish(&mut self, id: Self::Id, flags: u32) -> Check {
        let code = self.state.records.finish_compaction(&key(id), flags);
        if let Some(suffix) = admission::outcome(code) {
            return Err(self.row.fault(suffix));
        }
        Ok(())
    }
}
