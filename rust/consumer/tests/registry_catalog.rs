//! Capture the same uncached catalog generations and registry limits on both hosts.
use ai_agent_sdk::{
    Chunk, Error, Finish, ModelRequest, model_stream,
    runtime::{CatalogLimits, ModelInfo, ModelRegistry, Refresh, RegistryError},
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::SystemTime,
};
type Test = Result<(), Box<dyn std::error::Error>>;

fn echo(_: ModelRequest) -> impl futures_util::Stream<Item = Result<Chunk, Error>> + Send + 'static {
    model_stream([Chunk::Finish(Finish::Stop)])
}

fn model() -> ModelInfo {
    ModelInfo {
        provider: "offline".into(),
        id: "gpt-6-luna".into(),
        name: "Example é🦋".into(),
        description: None,
    }
}

#[derive(Clone, Default)]
struct Fixture {
    rows: Arc<Mutex<Vec<ModelInfo>>>,
    calls: Arc<Mutex<Vec<(String, Refresh)>>>,
}

impl Fixture {
    fn registry(&self, limits: CatalogLimits) -> Result<ModelRegistry, RegistryError> {
        let registry = ModelRegistry::with_limits(limits)?;
        let source = self.clone();
        registry.register_with_catalog(["offline"], echo, move |provider, refresh| {
            let source = source.clone();
            async move {
                source
                    .calls
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((provider, refresh));
                let rows = source.rows.lock().unwrap_or_else(|e| e.into_inner()).clone();
                Ok(rows)
            }
        })?;
        Ok(registry)
    }

    fn set(&self, models: Vec<ModelInfo>) {
        *self.rows.lock().unwrap_or_else(|e| e.into_inner()) = models;
    }
    fn calls(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(id, _)| id.clone())
            .collect()
    }
}

fn result(actual: Result<Vec<ModelInfo>, RegistryError>) -> Value {
    match actual {
        Ok(rows) => json!(rows),
        Err(e) => json!({"code":e.code,"message":e.message}),
    }
}

#[tokio::test]
async fn catalog_refresh_matches_typescript() -> Test {
    let source = Fixture::default();
    let registry = source.registry(CatalogLimits::default())?;
    let mut snapshots = Vec::new();
    let refreshes = [Refresh::IfStale, Refresh::Force, Refresh::Force];
    for refresh in refreshes {
        let before = SystemTime::now();
        let snapshot = registry.model_catalog("offline", refresh).await?;
        assert!(snapshot.observed_at >= before);
        assert!(snapshot.observed_at <= SystemTime::now());
        snapshots.push(
            json!({"observedAt":"<now>","provider":snapshot.provider,"revision":snapshot.revision,
            "state":snapshot.state,"models":snapshot.models}),
        );
        let mut rows = vec![model()];
        if refresh == Refresh::Force {
            rows.push(ModelInfo {
                id: "fixture-2".into(),
                ..model()
            });
        }
        source.set(rows);
    }
    let expected: Value = serde_json::from_str(include_str!("registry_catalog.json"))?;
    assert_eq!(expected.get("snapshots"), Some(&json!(snapshots)));
    assert_eq!(expected.get("calls"), Some(&json!(source.calls())));
    let calls = source.calls.lock().map_err(|_| "catalog callback failed")?;
    assert!(calls.iter().map(|(_, refresh)| *refresh).eq(refreshes));
    Ok(())
}

#[tokio::test]
async fn catalog_limits_and_identity_match_typescript() -> Test {
    let expected: Value = serde_json::from_str(include_str!("registry_catalog.json"))?;
    let source = Fixture::default();
    let registry = source.registry(CatalogLimits {
        models: 2,
        ..CatalogLimits::default()
    })?;
    let mut failed = Vec::new();
    for rows in [
        vec![model(), model()],
        vec![model(), model(), model()],
        vec![ModelInfo {
            id: String::new(),
            ..model()
        }],
        vec![ModelInfo {
            name: String::new(),
            ..model()
        }],
        vec![ModelInfo {
            provider: "wrong".into(),
            ..model()
        }],
    ] {
        source.set(rows);
        failed.push(result(registry.list_models("offline").await));
    }
    failed.push(result(registry.list_models("missing").await));
    assert_eq!(
        expected.get("invalid"),
        Some(&json!({"failed":failed,"calls":source.calls()}))
    );
    source.set(vec![model()]);
    let size = u32::try_from(serde_json::to_vec(&[model()])?.len())?;
    let mut results = Vec::new();
    for bytes in [size, size.saturating_sub(1)] {
        let exact = source.registry(CatalogLimits {
            bytes,
            ..CatalogLimits::default()
        })?;
        results.push(result(exact.list_models("offline").await));
    }
    assert_eq!(expected.get("bytes"), Some(&json!({"size":size,"results":results})));
    Ok(())
}
