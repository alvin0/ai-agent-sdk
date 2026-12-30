//! Capture events at the same level as a TypeScript prepared call.
use ai_agent_sdk::{Chunk, Model, ModelRequest, ModelStream, runtime::http::HttpModel};
use futures_util::stream::unfold;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
fn event(chunk: &Chunk) -> Value {
    match chunk {
        Chunk::TextStart(index) => json!({"type":"block-start","index":index,"blockType":"text"}),
        Chunk::Delta { index, text } => json!({"type":"text-delta","index":index,"text":text}),
        Chunk::TextEnd { index, text } => json!({"type":"block-end","index":index,"block":{"type":"text","text":text}}),
        Chunk::Usage(usage) => json!({"type":"usage","usage":usage}),
        Chunk::UsageProgress(usage) => json!({"type":"usage-progress","usage":usage}),
        Chunk::Finish(finish) => json!({"type":"finish","reason":{"kind":finish.kind()}}),
        other => json!(format!("{other:?}")),
    }
}

pub struct Capture(pub HttpModel, pub Arc<Mutex<Vec<Value>>>);

impl Model for Capture {
    fn stream(&self, mut request: ModelRequest) -> ModelStream {
        // Match the direct adapter call in the reference fixture. The session normally
        // appends an agent-mode instruction to the configured system prompt.
        request.system = "Test".into();
        let events = self.1.clone();
        let state = (self.0.stream(request), events);
        ModelStream::new(unfold(state, |(mut stream, events)| async move {
            let item = stream.next().await?;
            if let Ok(chunk) = &item {
                events
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(event(chunk));
            }
            Some((item, (stream, events)))
        }))
    }
}
