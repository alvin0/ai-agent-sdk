//! A serial writer over the runtime journal's existing recovery and receipt state.
use super::{Journal, field, text};
use crate::{
    io::{
        AbortSignal, Host,
        bridge::sync_policy::{Fault, Host as Effects},
    },
    observability::{
        companion::dispatch,
        delivery::{DeliveryError, ExportAck, ObservationDeliveryBatch, ObservationEvent, RunTerminalRecord},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

type Result<T> = std::result::Result<T, DeliveryError>;

/// An audit journal with a durable cursor. Each successful batch has been synchronized.
#[non_exhaustive]
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalOptions {
    /// Parent directory of runtime-delivery. No default.
    pub root_dir: PathBuf,
    /// Rotate segments after 64 MiB by default.
    pub max_segment_bytes: Option<u64>,
    /// Refuse writes beyond 1 GiB of retained data by default.
    pub max_retained_bytes: Option<u64>,
    /// Retain acknowledged segments for seven days by default.
    pub acknowledged_retention_ms: Option<u64>,
}

impl JournalOptions {
    /// Select the audit durability boundary and standard retention limits.
    pub fn audit(root: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root.into(),
            max_segment_bytes: None,
            max_retained_bytes: None,
            acknowledged_retention_ms: None,
        }
    }

    /// Validate the limits and prepare a writer without touching the filesystem.
    pub fn writer(self) -> Result<Journal> {
        let fields = serde_json::to_value(self)?;
        let options = dispatch("journal.runtimeOptions", &Value::Null, &mut |operation, key| {
            Ok(match operation {
                "isOptions" | "validCallback" => Value::Bool(true),
                "field" if key == "mode" => json!("audit"),
                "field" | "limit" => field(&fields, key.as_str().unwrap_or_default()).clone(),
                _ => Value::Null,
            })
        })
        .map_err(invalid)?;
        Ok(Journal::new(&options.to_string())?)
    }
}

/// Record payloads retain their original event or terminal identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JournalItem {
    /// One sanitized observation.
    Event(Box<ObservationEvent>),
    /// One final run accounting record.
    Terminal(Box<RunTerminalRecord>),
}

/// One recovered and validated frame.
#[derive(Debug, Deserialize)]
pub struct JournalRecord {
    /// Segment filename, relative to runtime-delivery.
    pub segment: String,
    /// One-based frame number.
    pub line: u64,
    /// Validated payload.
    pub item: JournalItem,
}

/// Recovery outcome in segment and line order.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalRecovery {
    /// Intact, validated frames.
    pub records: Vec<JournalRecord>,
    /// Files repaired by truncating a torn tail.
    pub truncated_segments: Vec<String>,
    /// Files quarantined because the final frame was corrupt.
    pub quarantined_segments: Vec<String>,
}

fn invalid(fault: Fault) -> DeliveryError {
    DeliveryError::new(fault.message)
}

fn capture(item: &impl Serialize, effects: &mut Effects<'_>) -> Result<Value> {
    let payload = serde_json::to_string(item)?;
    dispatch("journal.runtimeCapture", &Value::String(payload), effects).map_err(invalid)
}

impl Journal {
    /// Export one ordered batch. A serial owner must run each submission through settlement.
    pub async fn deliver(
        &mut self,
        batch: &ObservationDeliveryBatch,
        (host, signal): (&impl Host, &AbortSignal),
        effects: &mut Effects<'_>,
    ) -> Result<ExportAck> {
        self.decide("available", &Value::Null)?;
        let mut items = Vec::new();
        for event in &batch.events {
            items.push(capture(event, effects)?);
        }
        for record in &batch.run_records {
            items.push(capture(record, effects)?);
        }
        let facts = json!({"batchId":batch.id,"items":items});
        let plan = dispatch("journal.runtimeBatch", &facts, effects).map_err(invalid)?;
        let receipt = self.decide("claimBatch", &plan)?;
        if text(&receipt, "kind") == "write" {
            let result = self.append_items(&items, field(&plan, "keys"), (host, signal)).await;
            let settled = json!({"batchId":batch.id,"id":field(&receipt,"id"),"success":result.is_ok()});
            self.decide("settleBatch", &settled)?;
            result?;
        }
        Ok(serde_json::from_value(field(&plan, "acknowledgment").clone())?)
    }

    async fn append_items(
        &self,
        items: &[Value],
        keys: &Value,
        (host, signal): (&impl Host, &AbortSignal),
    ) -> Result<()> {
        for item in items {
            let stage = self.decide("claimStage", item)?;
            if text(&stage, "kind") == "write" {
                self.stage(host, item, signal).await?;
            }
        }
        self.commit(host, keys, signal).await?;
        Ok(())
    }

    /// Stop admission, synchronize the last records and close the current file.
    pub async fn shutdown(&mut self, host: &impl Host, signal: &AbortSignal) -> Result<()> {
        self.decide("beginClose", &Value::Null)?;
        self.close(host, signal).await?;
        Ok(())
    }
}
