//! Metadata, direct options and the raw request all retain the caller's vocabulary.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Error, Finish, History, HistoryWrite, Model, ModelModality, ModelRequest, ModelStream,
    model_stream, run_agent, run_turn,
    runtime::{ModelDiscovery, ModelRegistry, ResolvedModelInfo},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Media;

impl Model for Media {
    fn resolve_model(&self, provider: String, id: String, _: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        Box::pin(async move {
            let mut info = ResolvedModelInfo::new(provider, &id);
            let output: &[&str] = match id.as_str() {
                "default" => return Ok(info),
                "extended" => &["audio", "text", "video"],
                "duplicate" => &["text", "text"],
                "invalid" => &[""],
                _ => &[],
            };
            info.input_modalities = Some(vec![ModelModality::Document, ModelModality::Text]);
            info.output_modalities = Some(output.iter().copied().map(ModelModality::from).collect());
            Ok(info)
        })
    }
    fn stream(&self, _: ModelRequest) -> ModelStream {
        ModelStream::new(model_stream([Chunk::Finish(Finish::Stop)]))
    }
}

async fn discovery() -> Test<Vec<Value>> {
    let registry = ModelRegistry::default();
    let _handle = registry.register(["p"], Media)?;
    let mut rows = Vec::new();
    for id in ["default", "extended", "empty", "duplicate", "invalid"] {
        let row = match registry.resolve_model_info("p", id, Cancel::new()).await {
            Ok(info) => {
                let output = info
                    .output_modalities
                    .map_or_else(|| json!("absent"), |value| json!(value));
                json!([info.input_modalities, output])
            }
            Err(Error::Model { code, message, .. }) => json!([code, message]),
            Err(error) => return Err(error.into()),
        };
        rows.push(row);
    }
    Ok(rows)
}

async fn requests() -> Test<Vec<Value>> {
    let requests = Arc::new(Mutex::new(Vec::new()));
    for entry in [run_turn, run_agent] {
        let seen = requests.clone();
        let agent = Agent::builder("desk")
            .model("p", "gpt-6-luna")
            .input_modalities([ModelModality::Image, ModelModality::Text])
            .build()?;
        let session = agent.session().model_provider("p", move |request: ModelRequest| {
            seen.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(json!(request.input_modalities));
            model_stream([
                Chunk::text_start(0),
                Chunk::delta(0, "ok"),
                Chunk::text_end(0, "ok"),
                Chunk::Finish(Finish::Stop),
            ])
        });
        let mut history = History::new(Default::default())?;
        history.append(HistoryWrite::user("prompt", "hi"))?;
        entry(session, history)?.stream().finish().await?;
    }
    let rows = requests.lock().map_err(|_| "requests")?.clone();
    Ok(rows)
}

#[tokio::test]
async fn distinct_provider_modalities_survive_resolution_and_direct_turns() -> Test {
    let rows = json!({"discovery":discovery().await?,"requests":requests().await?});
    assert_eq!(
        rows,
        serde_json::from_str::<Value>(include_str!("model_modalities.json"))?
    );
    let mut request = ModelRequest::new("p", "gpt-6-luna");
    request.input_modalities = Some(Arc::from([ModelModality::from("audio"), ModelModality::Document]));
    assert_eq!(json!(request.input_modalities), json!(["audio", "document"]));
    assert_eq!(
        serde_json::from_value::<ModelModality>(json!("audio"))?,
        ModelModality::from("audio")
    );
    Ok(())
}
