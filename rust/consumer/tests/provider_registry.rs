//! Adapter handles publish aliases in one transaction and do not remove another handle's routes.
use ai_agent_sdk::{
    Agent, Chunk, Finish, ModelRequest, Runtime, model_stream,
    runtime::{ModelRegistry, RegistryError},
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
type Test = Result<(), Box<dyn std::error::Error>>;

fn echo(
    request: ModelRequest,
) -> impl futures_util::Stream<Item = Result<Chunk, ai_agent_sdk::Error>> + Send + 'static {
    model_stream([Chunk::text_end(0, request.provider), Chunk::Finish(Finish::Stop)])
}

fn attempt<T>(result: Result<T, RegistryError>) -> Value {
    result
        .err()
        .map_or(Value::Null, |error| json!({"code":error.code,"message":error.message}))
}

fn ids(registry: &ModelRegistry) -> Vec<String> {
    registry.providers().into_iter().map(|provider| provider.id).collect()
}

#[test]
fn atomic_replacement_and_disposal_match_typescript() -> Test {
    let registry = ModelRegistry::new();
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = events.clone();
    let listener = registry.on_update(move |current| {
        captured
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(ids(current));
    });
    let mut first = registry.register(["a", "alias"], echo)?;
    let mut second = registry.register(["b"], echo)?;
    let initial = registry
        .providers()
        .into_iter()
        .map(|provider| json!({"id":provider.id,"name":provider.name}))
        .collect::<Vec<_>>();
    let rejected = [
        attempt(registry.register(Vec::<String>::new(), echo)),
        attempt(registry.register([""], echo)),
        attempt(registry.register(["repeat", "repeat"], echo)),
        attempt(registry.register(["z", "b"], echo)),
        attempt(first.replace(["x", "b"])),
    ];
    let retained = ids(&registry);
    first.replace(["alias", "new"])?;
    first.replace(["alias", "new"])?;
    let empty = attempt(first.replace(Vec::<String>::new()));
    first.dispose()?;
    let mut third = registry.register(["a", "alias"], echo)?;
    first.dispose()?;
    let stale = attempt(first.replace(["free"]));
    let after = ids(&registry);
    second.dispose()?;
    drop(listener);
    third.dispose()?;
    let events = events.lock().map_err(|_| "listener failed")?;
    let report = json!({"initial":initial,"rejected":rejected,"retained":retained,"empty":empty,"stale":stale,
        "after":after,"events":*events,"final":ids(&registry)});
    let expected: Value = serde_json::from_str::<Value>(include_str!("routing.json"))?
        .get("registry")
        .cloned()
        .ok_or("missing registry fixture")?;
    assert_eq!(report, expected);
    Ok(())
}

#[tokio::test]
async fn new_sessions_see_live_providers_and_open_sessions_keep_their_model() -> Test {
    let registry = ModelRegistry::new();
    let runtime = Runtime::builder().model_registry(registry.clone()).build()?;
    let agent = Agent::builder("caller").model("alias", "gpt-6-luna").build()?;
    assert!(runtime.session(&agent).open().is_err());
    let mut handle = registry.register(["main", "alias"], echo)?;
    let mut session = runtime.session(&agent).open()?;
    handle.replace(["main"])?;
    assert!(runtime.session(&agent).open().is_err());
    let result = session.run("hello").await?;
    assert_eq!(result.text, "alias");
    assert_eq!(result.report.model_calls, 1);
    handle.dispose()?;
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}
