//! One provider's cached discovery under expiry, failure and concurrent calls.
use ai_agent_sdk::{
    Error,
    runtime::http::{CatalogModel, CatalogPolicy, ProviderCatalog},
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::Notify,
    time::{advance, timeout},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn policy() -> CatalogPolicy {
    CatalogPolicy {
        ttl: Duration::from_millis(100),
        stale_ttl: Duration::from_millis(200),
        failure_backoff: Duration::from_millis(50),
        ..CatalogPolicy::default()
    }
}

async fn freshness() -> Value {
    let calls = Arc::new(AtomicU32::new(0));
    let discover = calls.clone();
    let catalog = ProviderCatalog::new(policy(), move || {
        let count = discover.fetch_add(1, Ordering::Relaxed) + 1;
        async move {
            if matches!(count, 2 | 3) {
                return Err(Error::model("SERVER", "unavailable"));
            }
            Ok(vec![CatalogModel::new(format!("model-{count}"))])
        }
    });
    let mut history = Vec::new();
    let mut last = 0;
    for now in [0, 99, 100, 149, 290, 300, 340] {
        advance(Duration::from_millis(now - last)).await;
        last = now;
        let rows = catalog.resolve().await;
        let ids = rows.iter().map(|entry| &entry.id).collect::<Vec<_>>();
        history.push(json!({"now":now,"ids":ids,"calls":calls.load(Ordering::Relaxed)}));
    }
    Value::Array(history)
}

async fn overlapping(abort: bool) -> Test<Value> {
    let release = Arc::new(Notify::new());
    let wait = release.clone();
    let calls = Arc::new(AtomicU32::new(0));
    let count = calls.clone();
    let catalog = ProviderCatalog::new(policy(), move || {
        let first = count.fetch_add(1, Ordering::Relaxed) == 0;
        let wait = wait.clone();
        async move {
            if first {
                wait.notified().await;
            }
            Ok(vec![CatalogModel::new(if first { "first" } else { "second" })])
        }
    });
    let mut leader = Box::pin(catalog.resolve());
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(leader.as_mut().poll(&mut cx).is_pending());
    let mut follower = Box::pin(catalog.resolve());
    assert!(follower.as_mut().poll(&mut cx).is_pending());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    let initial = if abort {
        drop(leader);
        json!("stopped")
    } else {
        release.notify_one();
        json!(leader.await.iter().map(|m| &m.id).collect::<Vec<_>>())
    };
    let next = timeout(Duration::from_secs(1), follower).await?;
    let followed = next.iter().map(|m| &m.id).collect::<Vec<_>>();
    Ok(json!({"initial":initial,"followed":followed,"calls":calls.load(Ordering::Relaxed)}))
}

#[tokio::test(start_paused = true)]
async fn discovery_follows_provider_policy() -> Test {
    let expected: Value = serde_json::from_str(include_str!("provider_catalog.json"))?;
    let actual = json!({"history":freshness().await,"shared":overlapping(false).await?,
        "takeover":overlapping(true).await?});
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_discovery_configures_the_same_model_and_bounds_retained_rows() -> Test {
    use ai_agent_sdk::runtime::http::{OpenAi, ProviderConfig};
    let discover = || async {
        let mut row = CatalogModel::new("gpt-6-luna");
        row.name = Some("Offline fixture".into());
        row.context_window = Some(50000);
        Ok(vec![row])
    };
    let catalog = ProviderCatalog::new(policy(), discover);
    let options = catalog.configure(ProviderConfig::new(OpenAi::default())).await;
    let model = options.resolve_model("gpt-6-luna")?;
    assert_eq!(model.model.name, "Offline fixture");
    assert_eq!(model.context.ok_or("lost context budget")?.context_window, 50000);
    let mut small = policy();
    small.limits.bytes = 10;
    let capped = ProviderCatalog::new(small, discover);
    assert!(capped.resolve().await.is_empty());
    assert!(capped.failed());
    assert!(!catalog.failed());
    Ok(())
}
