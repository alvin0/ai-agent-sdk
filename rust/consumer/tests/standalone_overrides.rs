//! Per-checkpoint input from the external journal owner.
use ai_agent_sdk::{
    Agent, Chunk, Compaction, CompactionOptions, Error, Finish, History, HistoryWrite, ModelRequest, ToolSchema,
    model_stream,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<Value>>>);

impl Trace {
    fn record(&self, request: ModelRequest) -> [Chunk; 3] {
        let mut call = json!({"provider":request.provider, "model":request.model, "system":request.system,
            "maxTokens":request.max_tokens});
        if !request.tools.is_empty() {
            let tools: Vec<_> = request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "name":tool.name,"description":tool.description,"parameters":tool.parameters
                    })
                })
                .collect();
            if let Some(record) = call.as_object_mut() {
                record.insert("tools".into(), json!(tools));
            }
        }
        self.0.lock().unwrap_or_else(|err| err.into_inner()).push(call);
        [
            Chunk::text_end(0, "done"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }

    fn calls(&self) -> Vec<Value> {
        self.0.lock().unwrap_or_else(|err| err.into_inner()).clone()
    }
}

fn alternate() -> CompactionOptions {
    CompactionOptions::default()
        .model("q", "alternative")
        .max_tokens(30000)
        .system("Alternate instructions")
        .tools([ToolSchema {
            name: "clock".into(),
            description: "time".into(),
            parameters: json!({"type":"object"}),
            timeout: None,
        }])
}

#[tokio::test]
async fn request_changes_last_only_for_one_checkpoint() -> Result<(), Box<dyn std::error::Error>> {
    let baseline: Value = serde_json::from_str(include_str!("standalone_overrides.json"))?;
    let primary = Trace::default();
    let secondary = Trace::default();
    let p = primary.clone();
    let q = secondary.clone();
    let policy = Compaction {
        retain_tokens: Some(10),
        compaction_retries: 0,
        ..Default::default()
    };
    let mut compactor = Agent::builder("a")
        .model("p", "original")
        .max_tokens(128)
        .context_window(32000)
        .memory(false)
        .instructions("Original instructions")
        .compaction(Some(policy))
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| model_stream(p.record(request)))
        .model_provider("q", move |request: ModelRequest| model_stream(q.record(request)))
        .context_compactor()?;
    let mut summaries = Vec::new();
    for options in [None, Some(alternate()), None] {
        let mut history = journal()?;
        let timeout = Duration::from_secs(5);
        let result = match options {
            None => compactor.compact_now(&mut history, &[], timeout).await?,
            Some(input) => {
                compactor
                    .request(input)?
                    .compact_now(&mut history, &[], timeout)
                    .await?
            }
        };
        summaries.push(result.map(record));
    }
    assert_eq!(
        baseline.get("overrides"),
        Some(&json!({"summaries":summaries,"calls":[primary.calls(),secondary.calls()]}))
    );
    Ok(())
}
fn journal() -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("a", "remember this ".repeat(200)))?;
    history.append(HistoryWrite::user("b", "again ".repeat(120)))?;
    history.append(HistoryWrite::user("c", "keep me"))?;
    Ok(history)
}

fn record(answer: ai_agent_sdk::Compacted) -> Value {
    assert_eq!(answer.usage.total_tokens, Some(7));
    assert!(answer.authoritative);
    json!({
        "summary":answer.summary,"trigger":answer.trigger,"shadowedSeqs":answer.shadowed_seqs,
        "estimatedTokensBefore":answer.estimated_tokens_before,"estimatedTokensAfter":answer.estimated_tokens_after,
        "thresholdTokens":answer.threshold_tokens,"estimatedNonCompactableTokens":answer.estimated_non_compactable_tokens,
        "provider":answer.provider,"model":answer.model,
        "usage":{"inputTokens":answer.usage.input_tokens,"outputTokens":answer.usage.output_tokens}
    })
}

struct Catalog(Arc<std::sync::atomic::AtomicUsize>, Trace);
impl ai_agent_sdk::Model for Catalog {
    fn resolve_model(
        &self,
        provider: String,
        id: String,
        _: ai_agent_sdk::Cancel,
    ) -> ai_agent_sdk::runtime::ModelDiscovery<ai_agent_sdk::runtime::ResolvedModelInfo> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            let mut info = ai_agent_sdk::runtime::ResolvedModelInfo::new(provider, id);
            info.max_output_tokens = Some(17);
            info.context = Some(ai_agent_sdk::runtime::ContextWindow {
                context_window: 32000,
                default_context_window: None,
                max_context_window: None,
                standard_price_input_tokens: None,
                pricing_warning: None,
            });
            Ok(info)
        })
    }

    fn stream(&self, request: ModelRequest) -> ai_agent_sdk::ModelStream {
        ai_agent_sdk::ModelStream::new(model_stream(self.1.record(request)))
    }
}

#[tokio::test]
async fn pressure_tracks_catalog_capacity_and_current_reserve() -> Result<(), Box<dyn std::error::Error>> {
    let expected: Value = serde_json::from_str(include_str!("standalone_overrides.json"))?;
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let summaries = Trace::default();
    let mut compactor = Agent::builder("a")
        .model("p", "original")
        .memory(false)
        .compaction(Some(Compaction {
            retain_tokens: Some(10),
            summarization_provider: Some("s".into()),
            summarization_model: Some("short".into()),
            ..Default::default()
        }))
        .build()?
        .session()
        .model_provider("p", Catalog(count.clone(), Trace::default()))
        .model_provider("s", Catalog(Default::default(), summaries.clone()))
        .context_compactor()?;
    let mut thresholds = Vec::new();
    for limit in [128, 128, 30000, 128] {
        let request = compactor.request(CompactionOptions::default().max_tokens(limit))?;
        let result = request
            .compact_now(&mut journal()?, &[], Duration::from_secs(5))
            .await?;
        thresholds.push(result.and_then(|item| item.threshold_tokens));
    }
    let limits: Vec<_> = summaries
        .calls()
        .into_iter()
        .map(|call| call.get("maxTokens").cloned())
        .collect();
    let lookups = count.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        json!({"thresholds":thresholds,"lookups":lookups,"limits":limits}),
        expected.get("budgets").ok_or("fixture")?.clone()
    );
    Ok(())
}
