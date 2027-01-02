//! Keep response metadata inside the member that produced it, even on the same physical provider.
use super::{Chunk, Group, ModelRequest};
use crate::model::Message;
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) const OWNER: &str = "ai-agent-sdk.failover";
const PAYLOAD: &str = "response";

pub(crate) fn wrap<T>(id: T, response: T) -> [(&'static str, T); 2] {
    [(OWNER, id), (PAYLOAD, response)]
}

pub(crate) enum Projection {
    Restore(&'static str),
    Strip,
}

pub(crate) fn projection(matches: bool) -> Projection {
    if matches {
        Projection::Restore(PAYLOAD)
    } else {
        Projection::Strip
    }
}

impl Group {
    pub(super) fn owner(&self, index: u32) -> Value {
        let Some(id) = self.policy.name(self, index) else {
            return Value::Null;
        };
        // The original Rust builder permits duplicate providers without explicit member ids.
        if self.policy.ids.is_none() && self.candidates.iter().filter(|c| c.provider == id).nth(1).is_some() {
            return json!([id, index]);
        }
        Value::from(id)
    }
}

pub(super) fn tag(mut chunk: Chunk, owner: &Value) -> Chunk {
    if let Chunk::FinishWithReplay { replay, .. } = &mut chunk {
        let fields = wrap(owner.clone(), replay.response.take());
        replay.response = Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    }
    chunk
}

pub(crate) fn source(message: &Message) -> Option<&Value> {
    let source = message.extra.get("source")?;
    let Ok(replay) = has_replay(
        message.role == "assistant",
        || Ok::<_, std::convert::Infallible>(source.get("kind").is_some_and(|kind| kind == "model")),
        || Ok(source.get("replayState").is_some()),
    );
    replay.then_some(source)
}

pub(super) fn project(request: &mut ModelRequest, owner: &Value) {
    if !request.messages.iter().any(|row| source(row).is_some()) {
        return;
    }
    for row in request.messages.iter_mut() {
        let Some(src) = source(row) else {
            continue;
        };
        let response = src.pointer("/replayState/response");
        let owned = response.and_then(|value| value.get(OWNER)) == Some(owner);
        let message = Arc::make_mut(row);
        match projection(owned) {
            Projection::Restore(key) => {
                if let Some(wrapper) = message
                    .extra
                    .get_mut("source")
                    .and_then(|source| source.pointer_mut("/replayState/response"))
                {
                    *wrapper = wrapper.get_mut(key).map(Value::take).unwrap_or_default();
                }
            }
            Projection::Strip => {
                strip(message);
            }
        }
    }
}

pub(crate) fn has_replay<E>(
    assistant: bool,
    from_model: impl FnOnce() -> Result<bool, E>,
    replay: impl FnOnce() -> Result<bool, E>,
) -> Result<bool, E> {
    Ok(assistant && from_model()? && replay()?)
}

fn strip(message: &mut Message) {
    if let Some(fields) = message.extra.get_mut("source").and_then(Value::as_object_mut) {
        fields.retain(|name, _| matches!(name.as_str(), "kind" | "provider" | "model"));
    }
}

impl ModelRequest {
    /// Strip private replay state from messages produced by another adapter. Aliases of the same
    /// adapter keep their replay state. Only the request copy is changed.
    pub fn project_replay(&mut self, same_adapter: impl Fn(&str) -> bool) {
        for message in self.messages.iter_mut() {
            let Some(src) = source(message) else {
                continue;
            };
            let own = src.get("provider").and_then(Value::as_str).is_some_and(&same_adapter);
            if matches!(projection(own), Projection::Strip) {
                strip(Arc::make_mut(message));
            }
        }
    }
}
