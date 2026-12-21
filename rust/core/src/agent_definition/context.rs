use super::call;
use crate::{
    context_section::context_section_needs_resync,
    io::{
        AbortSignal, Host,
        bridge::policy::{Effect, Fault},
    },
    js_json_utf16::text_size,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

use super::context_constants::{
    CONTEXT_SECTION_INVALID as INVALID, CONTEXT_SECTION_PRODUCER_PREFIX as PREFIX,
    MAX_CONTEXT_SECTION_TEXT_BYTES as DEFAULT_BYTES,
};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn capture(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if operation == "contextDefine" {
        let id = host("id", Value::Null)?;
        let id = id.as_str().unwrap_or_default();
        if id.is_empty()
            || !id.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            })
        {
            let received = host("displayId", Value::Null)?;
            return Err(Fault::new(
                INVALID,
                format!(
                    "context section id must be kebab-case, received '{}'",
                    received.as_str().unwrap_or_default()
                ),
            ));
        }
        if host("canResolve", Value::Null)?.as_bool() != Some(true) {
            let id = host("displayId", Value::Null)?;
            return Err(Fault::new(
                INVALID,
                format!(
                    "context section '{}' must supply resolve()",
                    id.as_str().unwrap_or_default()
                ),
            ));
        }
        return host("bind", Value::Null);
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    if input.is_null() {
        return Ok(Value::Null);
    }
    while let Some(id) = host("captureNext", Value::Null)?.as_str() {
        if !seen.insert(id.to_owned()) {
            return Err(Fault::new(INVALID, format!("duplicate context section '{id}'")));
        }
        rows.push(json!(id));
    }
    Ok(json!(rows.len()))
}

#[derive(Clone, Deserialize, Serialize)]
struct LiveNode {
    seq: u64,
    text: String,
    revision: Option<String>,
    retracted: bool,
    generation: u64,
}

impl LiveNode {
    fn current(&self) -> Option<Value> {
        if self.retracted {
            return None;
        }
        self.revision
            .as_ref()
            .map(|revision| json!({"revision": revision, "text": self.text}))
    }
}

#[derive(Deserialize)]
struct SurfaceNode {
    seq: u64,
    text: String,
}

struct Section<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
    id: &'a str,
    producer: String,
    max_bytes: f64,
}

pub async fn reconcile(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let max_bytes = input.get("maxBytes").and_then(Value::as_f64).unwrap_or(DEFAULT_BYTES);
    let count = input.get("count").and_then(Value::as_u64).unwrap_or_default();
    for index in 0..count {
        if call(host, signal, "aborted", Value::Null).await?.as_bool() == Some(true) {
            break;
        }
        let id = call(host, signal, "sectionId", json!(index)).await?;
        let id = id.as_str().unwrap_or_default();
        let section = Section {
            host,
            signal,
            id,
            producer: format!("{PREFIX}{id}"),
            max_bytes,
        };
        section.reconcile(index).await?;
    }
    Ok(Value::Null)
}

impl<H: Host> Section<'_, H> {
    async fn call(&self, name: &str, payload: Value) -> Result<Value, Value> {
        call(self.host, self.signal, name, payload).await
    }

    async fn generation(&self) -> Result<u64, Value> {
        Ok(self.call("generation", Value::Null).await?.as_u64().unwrap_or_default())
    }

    async fn save(&self, node: Option<&LiveNode>) -> Result<(), Value> {
        self.call("save", json!([self.id, node])).await.map(|_| ())
    }

    async fn resync(&self) -> Result<Option<LiveNode>, Value> {
        let tracked = self.call("tracked", json!(self.id)).await?;
        let adopted = tracked.get("adopted").and_then(Value::as_bool).unwrap_or_default();
        let live: Option<LiveNode> = tracked
            .get("live")
            .and_then(|node| serde_json::from_value(node.clone()).ok());
        let generation = self.generation().await?;
        let same_generation = live.as_ref().is_some_and(|node| node.generation == generation);
        if !context_section_needs_resync(adopted, same_generation) {
            return Ok(live);
        }
        self.call("adopt", json!(self.id)).await?;
        let surface = self.call("surface", json!(self.producer)).await?;
        let surface: Vec<SurfaceNode> =
            serde_json::from_value(surface).map_err(|error| json!({"message": error.to_string()}))?;
        let found = surface.into_iter().last().map(|node| {
            let matched = live.filter(|live| live.seq == node.seq);
            LiveNode {
                seq: node.seq,
                text: node.text,
                revision: matched.as_ref().and_then(|live| live.revision.clone()),
                retracted: matched.is_some_and(|live| live.retracted),
                generation,
            }
        });
        self.save(found.as_ref()).await?;
        Ok(found)
    }

    async fn reconcile(&self, index: u64) -> Result<(), Value> {
        let node = self.resync().await?;
        let current = node.as_ref().and_then(LiveNode::current);
        let present = self
            .call(
                "resolve",
                json!({"index": index, "current": current, "name": self.producer}),
            )
            .await;
        match present {
            Err(error) => {
                self.call(
                    "warn",
                    json!(["context section resolve failed", {"section": self.id, "error": error}]),
                )
                .await?;
                Ok(())
            }
            Ok(present) if present.as_bool() != Some(true) => self.retract(index, node).await,
            Ok(_) => self.apply(node).await,
        }
    }

    async fn retract(&self, index: u64, node: Option<LiveNode>) -> Result<(), Value> {
        let Some(mut node) = node.filter(|node| !node.retracted) else {
            return Ok(());
        };
        let text = self.call("retraction", json!(index)).await?;
        let text = text.as_str().map_or_else(
            || format!("The previously provided '{}' context no longer applies.", self.id),
            str::to_owned,
        );
        if node.text == text {
            node.retracted = true;
            node.revision = None;
            return self.save(Some(&node)).await;
        }
        self.write(text, None, (true, Some(node.seq))).await
    }

    async fn apply(&self, node: Option<LiveNode>) -> Result<(), Value> {
        let revision = self.call("field", json!("revision")).await?;
        if !revision.is_string() || !self.call("field", json!("text")).await?.is_string() {
            self.call(
                "warn",
                json!(["context section returned an invalid state", {"section": self.id}]),
            )
            .await?;
            return Ok(());
        }
        let previous = node.as_ref().map(|node| node.seq);
        if let Some(mut node) = node.filter(|node| !node.retracted) {
            if node.revision.as_deref() == self.call("field", json!("revision")).await?.as_str() {
                return Ok(());
            }
            if Some(node.text.as_str()) == self.call("field", json!("text")).await?.as_str() {
                node.revision = self.call("field", json!("revision")).await?.as_str().map(str::to_owned);
                return self.save(Some(&node)).await;
            }
        }
        let byte_text = self.call("field", json!("text")).await?;
        let bytes = byte_text.as_str().map_or(0, |text| text_size(text).1);
        if bytes as f64 > self.max_bytes {
            self.call(
                "warn",
                json!(["context section exceeded its byte ceiling", {
                    "section": self.id, "bytes": bytes, "maxTextBytes": self.max_bytes,
                }]),
            )
            .await?;
            return Ok(());
        }
        let text = self
            .call("field", json!("text"))
            .await?
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let revision = self.call("field", json!("revision")).await?.as_str().map(str::to_owned);
        self.write(text, revision, (false, previous)).await
    }

    async fn write(
        &self,
        text: String,
        revision: Option<String>,
        (retracted, previous): (bool, Option<u64>),
    ) -> Result<(), Value> {
        self.call("message", json!({"producer": self.producer, "text": text}))
            .await?;
        let mut seq = None;
        if let Some(previous) = previous {
            match self.call("append", json!(previous)).await {
                Ok(value) => seq = value.as_u64(),
                Err(_) => self.save(None).await?,
            }
        }
        let seq = match seq {
            Some(seq) => seq,
            None => self.call("append", Value::Null).await?.as_u64().unwrap_or_default(),
        };
        let generation = self.generation().await?;
        self.save(Some(&LiveNode {
            seq,
            text,
            revision,
            retracted,
            generation,
        }))
        .await
    }
}
