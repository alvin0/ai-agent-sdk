//! Pack only retrievable observations after enough full exposures to a model.
mod bridge;
use crate::js_json_utf16::{from_units, units};
pub use bridge::project;
use serde::{Deserialize, Serialize};

/// Observation candidates collected by the binding. Missing options are resolved before admission.
#[derive(Deserialize)]
pub struct Request {
    #[serde(flatten)]
    policy: Policy,
    observations: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Policy {
    pub threshold: usize,
    pub reduction_threshold: usize,
    pub summary_bytes: usize,
    pub full_requests: usize,
    pub max_observations: usize,
    pub has_reducer: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Candidate {
    pub key: String,
    pub text: String,
    pub tool_name: String,
    pub call_id: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Stored<L> {
    text: String,
    record: Record,
    pub exposures: usize,
    log: Option<L>,
    reduction_attempted: bool,
    reduced: Option<String>,
    packed: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Record {
    pub locator: String,
    pub retrieval: String,
    pub bytes: usize,
}

pub(super) enum Metric {
    Packed,
    Verified,
    Rejected,
}

pub(super) trait Port {
    fn bytes(text: &str) -> usize {
        text.len()
    }
    fn prefix(text: &str, limit: usize) -> String {
        text.get(..text.floor_char_boundary(limit))
            .unwrap_or_default()
            .to_owned()
    }
    type Error;
    type Log: Clone;
    async fn read(&self, key: &str) -> Result<(Option<Stored<Self::Log>>, usize), Self::Error>;
    async fn log(&self, item: &Candidate) -> Result<Option<Self::Log>, Self::Error>;
    async fn save(&self, item: &Candidate) -> Option<Record>;
    async fn retained(&self, locator: &str) -> bool;
    async fn reduce(&self, text: &str, log: &Self::Log) -> Result<Option<String>, Self::Error>;
    async fn persist(&self, key: &str, record: &Stored<Self::Log>) -> Result<(), Self::Error>;
    async fn metric(&self, metric: Metric) -> Result<(), Self::Error>;
    async fn lines(&self, text: &str) -> Result<Vec<u32>, Self::Error>;
}

impl Policy {
    pub(super) async fn project<P: Port>(&self, host: &P, item: &Candidate) -> Result<Option<String>, P::Error> {
        let (stored, count) = host.read(&item.key).await?;
        if stored.as_ref().is_some_and(|r| r.text != item.text) {
            return Ok(None);
        }
        let bytes = stored.as_ref().map_or_else(|| P::bytes(&item.text), |r| r.record.bytes);
        let large = bytes > self.threshold;
        let log = match &stored {
            Some(r) => r.log.clone(),
            None if bytes > self.reduction_threshold => host.log(item).await?,
            None => None,
        };
        let reducible = self.has_reducer && log.is_some() && bytes > self.reduction_threshold;
        if !large && !reducible {
            return Ok(None);
        }
        let stored = match stored {
            Some(record) => record,
            None if count < self.max_observations => {
                let Some(record) = host.save(item).await else {
                    return Ok(None);
                };
                if record.bytes != bytes || record.locator.is_empty() || record.retrieval.is_empty() {
                    return Ok(None);
                }
                let state = Stored {
                    text: item.text.clone(),
                    record,
                    exposures: 0,
                    log,
                    reduction_attempted: false,
                    reduced: None,
                    packed: None,
                };
                host.persist(&item.key, &state).await?;
                state
            }
            None => return Ok(None),
        };
        if large && stored.exposures < self.full_requests {
            return Ok(None);
        }
        if !host.retained(&stored.record.locator).await {
            return Ok(None);
        }
        if let Some(text) = stored.packed {
            host.metric(Metric::Packed).await?;
            return Ok(Some(text));
        }
        if reducible {
            return self.reduce(host, &item.key, stored).await;
        }
        self.pack(host, &item.key, stored).await
    }

    async fn reduce<P: Port>(
        &self,
        host: &P,
        key: &str,
        mut stored: Stored<P::Log>,
    ) -> Result<Option<String>, P::Error> {
        if !stored.reduction_attempted
            && let Some(log) = &stored.log
        {
            stored.reduction_attempted = true;
            host.persist(key, &stored).await?;
            stored.reduced = host.reduce(&stored.text, log).await?;
            host.persist(key, &stored).await?;
            host.metric(if stored.reduced.is_some() {
                Metric::Verified
            } else {
                Metric::Rejected
            })
            .await?;
        }
        if stored.reduced.is_none() {
            return Ok(None);
        }
        self.pack(host, key, stored).await
    }

    async fn pack<P: Port>(&self, host: &P, key: &str, mut stored: Stored<P::Log>) -> Result<Option<String>, P::Error> {
        let Record {
            locator,
            retrieval,
            bytes,
        } = &stored.record;
        let header = format!("[Observation stored. ID: {locator}; bytes: {bytes}]\n{retrieval}\n");
        let body = if let Some(reduced) = &stored.reduced {
            reduced.clone()
        } else {
            let selected = host.lines(&stored.text).await?;
            let lines: Vec<_> = stored.text.split('\n').collect();
            let evidence = selected
                .iter()
                .filter_map(|line| {
                    let line = usize::try_from(*line).ok()?;
                    Some(format!("{line}: {}", lines.get(line.checked_sub(1)?)?))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let room = self
                .summary_bytes
                .saturating_sub(P::bytes(&header) + P::bytes(&evidence) + 40);
            if room == 0 {
                return Ok(None);
            }
            let prefix = P::prefix(&stored.text, room);
            format!("{prefix}\n[Preview; omitted text is retrievable]\n{evidence}")
        };
        let text = header + &body;
        if P::bytes(&text) >= *bytes {
            return Ok(None);
        }
        stored.packed = Some(text.clone());
        host.persist(key, &stored).await?;
        host.metric(Metric::Packed).await?;
        Ok(Some(text))
    }
}
fn wire_prefix(text: &str, limit: usize) -> String {
    let units = units(text);
    let mut remaining = limit;
    let mut end = 0;
    for unit in char::decode_utf16(units.iter().copied()) {
        let (bytes, width) = unit.map_or((3, 1), |character| (character.len_utf8(), character.len_utf16()));
        if bytes > remaining {
            break;
        }
        remaining -= bytes;
        end += width;
    }
    from_units(units.into_iter().take(end))
}

/// Distinguish the nested position even when a single invocation returns several text blocks.
/// The binding joins these segments natively so isolated UTF-16 units survive unchanged.
pub(crate) fn address<T: Clone>(message: T, call: T, index: T, separator: T) -> [T; 5] {
    [message, separator.clone(), call, separator, index]
}

/// Unnamed calls remain eligible. The retrieval tool's own answers must never be packed.
pub(crate) fn candidate_tool<T>(
    name: Option<T>,
    empty: impl FnOnce() -> T,
    reader: impl FnOnce(&T) -> bool,
) -> Option<T> {
    let name = name.unwrap_or_else(empty);
    (!reader(&name)).then_some(name)
}

/// A checkpoint may arrive while the store or reducer is in flight. Never roll back its count.
pub(crate) fn exposures<T, E>(current: Option<T>, initial: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    current.map_or_else(initial, Ok)
}
