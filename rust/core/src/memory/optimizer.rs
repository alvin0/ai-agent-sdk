use crate::{
    io::{AbortSignal, Host, bridge::callback_error},
    js_json_utf16::{from_units, text_size, units},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

type Output = Result<Value, Value>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    threshold: usize,
    reduction_threshold: usize,
    summary_bytes: usize,
    full_requests: usize,
    max_observations: usize,
    has_reducer: bool,
    observations: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    key: String,
    text: String,
    tool_name: String,
    call_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    text: String,
    record: Record,
    exposures: usize,
    log: Option<Value>,
    reduction_attempted: bool,
    reduced: Option<String>,
    packed: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct Record {
    locator: String,
    retrieval: String,
    bytes: usize,
}

pub async fn project(host: &impl Host, request: Request, signal: &AbortSignal) -> Output {
    let mut patches = Vec::new();
    for (index, candidate) in request.observations.iter().enumerate() {
        let actor = Project {
            host,
            request: &request,
            signal,
        };
        if let Some(text) = actor.project_candidate(candidate).await? {
            patches.push(json!([index, text]));
        }
    }
    Ok(json!(patches))
}

struct Project<'a, H> {
    host: &'a H,
    request: &'a Request,
    signal: &'a AbortSignal,
}

impl<H: Host> Project<'_, H> {
    async fn call(&self, effect: &str, input: Value) -> Output {
        self.signal
            .race(self.host.call(effect, input, self.signal))
            .await
            .map_err(callback_error)
    }

    async fn project_candidate(&self, candidate: &Candidate) -> Result<Option<String>, Value> {
        let context = self.call("optimizer.readState", json!(candidate.key)).await?;
        let stored: Option<Stored> = context
            .get("record")
            .cloned()
            .and_then(|stored| serde_json::from_value(stored).ok());
        if stored.as_ref().is_some_and(|stored| stored.text != candidate.text) {
            return Ok(None);
        }
        let bytes = stored
            .as_ref()
            .map_or_else(|| text_size(&candidate.text).1, |stored| stored.record.bytes);
        let large = bytes > self.request.threshold;
        let log = self.identify_log(candidate, stored.as_ref(), bytes).await?;
        let reducible = self.request.has_reducer && log.is_some() && bytes > self.request.reduction_threshold;
        if !large && !reducible {
            return Ok(None);
        }
        let count = context.get("size").and_then(Value::as_u64).unwrap_or_default();
        let stored = if let Some(stored) = stored {
            Some(stored)
        } else if count < u64::try_from(self.request.max_observations).unwrap_or(u64::MAX) {
            self.save(candidate, bytes, log).await?
        } else {
            None
        };
        let Some(stored) = stored else { return Ok(None) };
        if large && stored.exposures < self.request.full_requests {
            return Ok(None);
        }
        self.use_stored(candidate, stored, reducible).await
    }

    async fn identify_log(
        &self,
        candidate: &Candidate,
        stored: Option<&Stored>,
        bytes: usize,
    ) -> Result<Option<Value>, Value> {
        if let Some(stored) = stored {
            return Ok(stored.log.clone());
        }
        if bytes <= self.request.reduction_threshold {
            return Ok(None);
        }
        let log = self
            .call("optimizer.identifyLog", json!([candidate.tool_name, candidate.text]))
            .await?;
        Ok((!log.is_null()).then_some(log))
    }

    async fn save(&self, candidate: &Candidate, bytes: usize, log: Option<Value>) -> Result<Option<Stored>, Value> {
        let (Ok(record), None) = (
            self.call(
                "optimizer.save",
                json!([candidate.text, candidate.tool_name, candidate.call_id]),
            )
            .await,
            self.signal.reason(),
        ) else {
            return Ok(None);
        };
        let Ok(record) = serde_json::from_value::<Record>(record) else {
            return Ok(None);
        };
        if record.bytes != bytes || record.locator.is_empty() || record.retrieval.is_empty() {
            return Ok(None);
        }
        let stored = Stored {
            text: candidate.text.clone(),
            record,
            exposures: 0,
            log,
            reduction_attempted: false,
            reduced: None,
            packed: None,
        };
        self.persist(candidate, &stored).await?;
        Ok(Some(stored))
    }

    async fn use_stored(
        &self,
        candidate: &Candidate,
        mut stored: Stored,
        reducible: bool,
    ) -> Result<Option<String>, Value> {
        let retained = self.call("optimizer.retained", json!(stored.record.locator)).await;
        if retained.ok().and_then(|retained| retained.as_bool()) != Some(true) {
            return Ok(None);
        }
        if let Some(text) = stored.packed {
            self.metric("packedObservations").await?;
            return Ok(Some(text));
        }
        if reducible && !stored.reduction_attempted {
            stored.reduction_attempted = true;
            self.persist(candidate, &stored).await?;
            let reduced = self.call("optimizer.reduce", json!([stored.text, stored.log])).await?;
            stored.reduced = reduced.as_str().map(str::to_owned);
            self.persist(candidate, &stored).await?;
            self.metric(if stored.reduced.is_some() {
                "verifiedReductions"
            } else {
                "rejectedReductions"
            })
            .await?;
        }
        if reducible && stored.reduced.is_none() {
            return Ok(None);
        }
        let Some(text) = self.pack(&stored).await? else {
            return Ok(None);
        };
        stored.packed = Some(text.clone());
        self.persist(candidate, &stored).await?;
        self.metric("packedObservations").await?;
        Ok(Some(text))
    }

    async fn persist(&self, candidate: &Candidate, stored: &Stored) -> Result<(), Value> {
        self.call("optimizer.storeState", json!([candidate.key, stored]))
            .await
            .map(|_| ())
    }

    async fn metric(&self, name: &str) -> Result<(), Value> {
        self.call("optimizer.metric", json!(name)).await.map(|_| ())
    }

    async fn pack(&self, stored: &Stored) -> Result<Option<String>, Value> {
        let Record {
            locator,
            retrieval,
            bytes,
        } = &stored.record;
        let header = format!("[Observation stored. ID: {locator}; bytes: {bytes}]\n{retrieval}\n");
        let body = if let Some(reduced) = &stored.reduced {
            reduced.clone()
        } else {
            let evidence = self.call("optimizer.diagnosticLines", json!(stored.text)).await?;
            let lines = stored.text.split('\n').collect::<Vec<_>>();
            let evidence = evidence
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|line| {
                    let line = usize::try_from(line.as_u64()?).ok()?;
                    Some(format!("{line}: {}", lines.get(line.checked_sub(1)?)?))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let room = self
                .request
                .summary_bytes
                .saturating_sub(text_size(&header).1 + text_size(&evidence).1 + 40);
            if room == 0 {
                return Ok(None);
            }
            let prefix = prefix(&stored.text, room);
            format!("{prefix}\n[Preview; omitted text is retrievable]\n{evidence}")
        };
        let result = header + &body;
        Ok((text_size(&result).1 < *bytes).then_some(result))
    }
}

fn prefix(text: &str, limit: usize) -> String {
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
