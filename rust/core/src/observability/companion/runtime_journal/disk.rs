use super::{Journal, fault, field, io, rows, text};
use crate::io::{AbortSignal, Host, HostError, bridge::callback_error};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) const SEGMENT_LIMIT: u64 = 65 * 1024 * 1024;
const CURSOR_LIMIT: u64 = 64 * 1024 * 1024;

pub(super) struct Segment {
    name: String,
    day: String,
    pub(super) path: Value,
    pub(super) bytes: u64,
}

struct Candidate {
    name: String,
    keys: Vec<String>,
    bytes: u64,
    mtime: f64,
    accepted: bool,
}

impl Journal {
    pub(super) async fn open(&self, host: &impl Host, root: &Value, signal: &AbortSignal) -> Result<(), HostError> {
        let day = host.call("runtimeJournal.clock", json!("day"), signal).await?;
        let identity = host.call("runtimeJournal.identity", Value::Null, signal).await?;
        let id = super::super::dispatch("journal.segmentId", field(&identity, "id"), &mut |_, _| Ok(Value::Null))
            .map_err(|error| fault("type", &error.message))?;
        let day = day.as_str().unwrap_or_default();
        let name = format!(
            "{day}-{}-{}-{}.jsonl",
            field(&identity, "pid"),
            id.as_str().unwrap_or_default(),
            text(&identity, "nonce")
        );
        let path = host
            .call(
                "runtimeJournal.open",
                json!({"root": root, "name": name, "day": day}),
                signal,
            )
            .await?;
        self.0.borrow_mut().current = Some(Segment {
            name,
            day: day.into(),
            path,
            bytes: 0,
        });
        Ok(())
    }

    pub(super) async fn rotate(&self, host: &impl Host, incoming: u64, signal: &AbortSignal) -> Result<(), HostError> {
        if self.0.borrow().current.is_none() {
            let root = self.0.borrow().root()?;
            return self.open(host, &root, signal).await;
        }
        let day = host.call("runtimeJournal.clock", json!("day"), signal).await?;
        let rotate = {
            let state = self.0.borrow();
            state.current.as_ref().is_some_and(|segment| {
                day != segment.day || (segment.bytes > 0 && segment.bytes + incoming > state.options.max_segment_bytes)
            })
        };
        if rotate {
            self.sync(host, signal).await?;
            self.close_segment(host).await?;
            let root = self.0.borrow().root()?;
            self.open(host, &root, signal).await?;
        }
        Ok(())
    }

    pub(super) async fn require_capacity(
        &self,
        host: &impl Host,
        (incoming, priority): (u64, &str),
        signal: &AbortSignal,
    ) -> Result<(), HostError> {
        let (root, maximum) = {
            let state = self.0.borrow();
            (state.root()?, state.options.max_retained_bytes)
        };
        if retained_bytes(host, &root, signal).await?.saturating_add(incoming) <= maximum {
            return Ok(());
        }
        self.cleanup(host, &root, signal).await?;
        if retained_bytes(host, &root, signal).await?.saturating_add(incoming) <= maximum {
            return Ok(());
        }
        let message = if priority == "critical" {
            "runtime journal capacity contains unacknowledged critical records"
        } else {
            "runtime journal capacity is exhausted"
        };
        Err(HostError::Callback(
            json!({"nodeFault": "io", "message": message, "capacity": true}),
        ))
    }

    pub(super) async fn cleanup(&self, host: &impl Host, root: &Value, signal: &AbortSignal) -> Result<(), HostError> {
        let mut candidates = self.candidates(host, root, signal).await?;
        let (current, maximum, retention) = {
            let state = self.0.borrow();
            (
                state.current.as_ref().map_or(0, |segment| segment.bytes),
                state.options.max_retained_bytes,
                state.options.acknowledged_retention_ms,
            )
        };
        let mut retained = candidates
            .iter()
            .fold(current, |total, candidate| total.saturating_add(candidate.bytes));
        let now = host
            .call("runtimeJournal.clock", json!("epoch"), signal)
            .await?
            .as_f64()
            .unwrap_or_default();
        candidates.sort_by(|left, right| left.mtime.total_cmp(&right.mtime));
        let mut cursor_changed = false;
        for candidate in candidates {
            if !candidate.accepted || (now - candidate.mtime < retention && retained <= maximum) {
                continue;
            }
            host.call(
                "runtimeJournal.unlink",
                json!({"root": root, "name": candidate.name}),
                signal,
            )
            .await?;
            retained -= candidate.bytes;
            let mut state = self.0.borrow_mut();
            for key in candidate.keys {
                state.payloads.remove(&key);
                cursor_changed |= state.accepted.remove(&key);
            }
        }
        if cursor_changed {
            let reclaimed = self.0.borrow_mut().reclaim_batches();
            if !reclaimed.is_empty() {
                host.call("runtimeJournal.dropReceipts", json!(reclaimed), signal)
                    .await?;
            }
            self.persist_cursor(host, root, signal).await?;
        }
        if retained > maximum {
            return Err(io("runtime journal retention cap contains unacknowledged records"));
        }
        Ok(())
    }

    async fn candidates(
        &self,
        host: &impl Host,
        root: &Value,
        signal: &AbortSignal,
    ) -> Result<Vec<Candidate>, HostError> {
        let records = host.call("runtimeJournal.read", root.clone(), signal).await?;
        let mut candidates = Vec::new();
        let groups = records
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .chunk_by(|left, right| left.get("segment") == right.get("segment"));
        for records in groups {
            let Some(name) = records
                .first()
                .and_then(|record| record.get("segment"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if self
                .0
                .borrow()
                .current
                .as_ref()
                .is_some_and(|segment| segment.name == name)
            {
                continue;
            }
            let meta = host
                .call("runtimeJournal.stat", json!({"root": root, "name": name}), signal)
                .await?;
            let keys = records
                .iter()
                .map(|record| text(record, "key").to_owned())
                .collect::<Vec<_>>();
            let accepted = keys.iter().all(|key| self.0.borrow().accepted.contains(key));
            candidates.push(Candidate {
                name: name.to_owned(),
                keys,
                bytes: size(&meta),
                mtime: field(&meta, "mtimeMs").as_f64().unwrap_or_default(),
                accepted,
            });
        }
        Ok(candidates)
    }

    pub(super) async fn persist_cursor(
        &self,
        host: &impl Host,
        root: &Value,
        signal: &AbortSignal,
    ) -> Result<(), HostError> {
        let cursor = {
            let state = self.0.borrow();
            let mut keys: Vec<_> = state.accepted.iter().collect();
            keys.sort_by_cached_key(|key| crate::js_json_utf16::units(key));
            let cursor = json!({"schemaVersion": 1, "acceptedItemKeys": keys});
            crate::js_json_utf16::decode_with(cursor.to_string(), true)
        };
        if cursor.len() as u64 > CURSOR_LIMIT {
            return Err(io("runtime journal cursor exceeds its persistence bound"));
        }
        host.call(
            "runtimeJournal.persist",
            json!({"root": root, "cursor": cursor}),
            signal,
        )
        .await?;
        Ok(())
    }
}

async fn retained_bytes(host: &impl Host, root: &Value, signal: &AbortSignal) -> Result<u64, HostError> {
    let names = host.call("runtimeJournal.list", root.clone(), signal).await?;
    let names: Vec<_> = rows(&names)
        .filter_map(Value::as_str)
        .filter(|name| name.ends_with(".jsonl"))
        .collect();
    let stats = host
        .call("runtimeJournal.stats", json!({"root": root, "names": names}), signal)
        .await?;
    Ok(rows(&stats).fold(0_u64, |bytes, info| bytes.saturating_add(size(info))))
}

fn size(input: &Value) -> u64 {
    field(input, "size").as_u64().unwrap_or_default()
}

pub(super) async fn load_cursor(
    host: &impl Host,
    root: &Value,
    signal: &AbortSignal,
) -> Result<HashSet<String>, HostError> {
    let result = read_cursor(host, root, signal).await;
    match result {
        Err(HostError::Callback(value)) if value.get("code") == Some(&json!("ENOENT")) => Ok(HashSet::new()),
        Err(error) => Err(HostError::Callback(json!({
            "nodeFault": "corrupt", "message": "runtime journal cursor is corrupt", "cause": callback_error(error)
        }))),
        Ok(keys) => Ok(keys),
    }
}

async fn read_cursor(host: &impl Host, root: &Value, signal: &AbortSignal) -> Result<HashSet<String>, HostError> {
    let info = host.call("runtimeJournal.cursorInfo", root.clone(), signal).await?;
    if field(&info, "file") != true || field(&info, "symlink") == true || size(&info) > CURSOR_LIMIT {
        return Err(cursor_error("unsafe cursor"));
    }
    let cursor = host.call("runtimeJournal.cursorJson", root.clone(), signal).await?;
    let values = cursor.get("acceptedItemKeys").and_then(Value::as_array);
    let Some(values) = values.filter(|_| field(&cursor, "schemaVersion") == 1) else {
        return Err(cursor_error("invalid cursor"));
    };
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|key| (1..=256).contains(&crate::js_json_utf16::text_size(key).0))
                .map(str::to_owned)
                .ok_or_else(|| cursor_error("invalid cursor"))
        })
        .collect()
}

fn cursor_error(message: &str) -> HostError {
    HostError::Callback(json!({"name": "Error", "message": message}))
}
