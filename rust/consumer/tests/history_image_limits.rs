//! Image admission through Session with the byte budgets of upgrade-history-image-limits.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, HistoryLimits, Image, ImagePersistence, ImageRetention, InputModality, Model,
    ModelRequest, ModelStream, UserMessage, model_stream,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Pictures(Arc<Mutex<Vec<usize>>>);
impl Model for Pictures {
    fn input_modalities(&self, _: &str) -> Option<&[InputModality]> {
        Some(&[InputModality::Text, InputModality::Image])
    }
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let count = request
            .messages
            .iter()
            .flat_map(|m| &m.content)
            .filter(|b| b.kind == "image")
            .count();
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(count);
        ModelStream::new(model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)]))
    }
}

type Test = Result<(), Box<dyn std::error::Error>>;

#[tokio::test]
async fn limits_apply_to_the_entries_that_will_survive_pruning() -> Test {
    let expected: Value = serde_json::from_str(include_str!("history_image_limits.json"))?;
    for (name, keep, attempts) in [
        ("repeated", 1, vec![2800, 2800]),
        ("tooLarge", 0, vec![4400]),
        ("refused", 1, vec![2800, 4400]),
    ] {
        let pictures = Pictures::default();
        let seen = pictures.0.clone();
        let mut session = Agent::builder("a")
            .model("p", "gpt-6-luna")
            .instructions("x")
            .compaction(None)
            .build()?
            .session()
            .model_provider("p", pictures)
            .history_limits(HistoryLimits {
                max_bytes: Some(5000),
                max_entry_bytes: Some(4000),
                ..Default::default()
            })
            .image_retention(ImageRetention::new(keep).persist(ImagePersistence::DropPruned))
            .open()?;
        let mut results = Vec::new();
        for size in attempts {
            let message = UserMessage::new().image(Image::base64("image/png", "A".repeat(size)));
            match session.run(message).await {
                Ok(response) => results.push(json!([response.text, response.reason.kind()])),
                Err(Error::Limit { message, .. }) => results.push(json!(format!("AgentRunError: {message}"))),
                Err(e) => return Err(e.into()),
            }
        }
        let original = serde_json::to_string(&session.snapshot()?)?.contains(&"A".repeat(2800));
        let images = seen.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            Some(&json!({"images":*images,"results":results,"original":original})),
            expected.get(name)
        );
    }
    Ok(())
}
