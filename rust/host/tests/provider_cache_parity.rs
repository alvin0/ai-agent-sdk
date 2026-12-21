use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError},
        provider_copilot,
        provider_http::{policy::dispatch, run_operation},
    },
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    error::Error,
    io,
    rc::Rc,
};

type TestResult = Result<(), Box<dyn Error>>;

fn fault(error: impl std::fmt::Debug) -> HostError {
    HostError::Other(format!("{error:?}"))
}

#[derive(Default)]
struct TokenSlots {
    entry: Value,
    inflight: Value,
    generation: u64,
    calls: Vec<&'static str>,
}

#[tokio::test(flavor = "current_thread")]
async fn token_cache_matches_typescript_recording() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/copilot/cache.json"))?;
    let slots = Rc::new(RefCell::new(TokenSlots::default()));
    let mut results = Vec::new();
    for (token, revision, now, invalidate) in [
        ("a", "1", 0, false),
        ("a", "1", 0, false),
        ("a", "2", 0, false),
        ("b", "1", 0, false),
        ("b", "1", 1_000_000, false),
        ("b", "1", 1_000_000, true),
    ] {
        if invalidate {
            slots.borrow_mut().entry = Value::Null;
        }
        let input = json!({ "token": token, "revision": revision, "marginMs": 100 });
        let admission = || admit_token(&mut slots.borrow_mut(), &input, token, now);
        let action = admission().map_err(fault)?;
        let first = results.is_empty();
        if action == "start" && first {
            assert_eq!(admission().map_err(fault)?, "join");
        }
        if action == "start" {
            let generation = slots.borrow().generation;
            let host = token_host(&slots, generation, token, revision)?;
            provider_copilot::run(&host, &AbortSignal::default(), &json!({ "cacheExchange": true }))
                .await
                .map_err(fault)?;
        }
        let generation = slots.borrow().generation;
        if first {
            results.push(generation);
        }
        results.push(generation);
    }
    assert_eq!(json!({ "calls": slots.borrow().calls, "results": results }), fixture);
    Ok(())
}

fn admit_token(slots: &mut TokenSlots, input: &Value, token: &'static str, now: u64) -> Result<Value, HostError> {
    dispatch("copilot:cacheAdmit", input, &mut |effect, payload| {
        Ok(match effect {
            "cachedSource" => slots.entry.clone(),
            "expiry" => json!({ "expiresAtMs": 1_000_000 }),
            "now" => json!(now),
            "generation" => json!(slots.generation),
            "inflight" => slots.inflight.clone(),
            "start" => {
                slots.generation = payload.as_u64().unwrap_or_default();
                slots.inflight = json!(token);
                slots.calls.push(token);
                json!("start")
            }
            action => json!(action),
        })
    })
    .map_err(fault)
}

fn token_host(
    slots: &Rc<RefCell<TokenSlots>>,
    generation: u64,
    token: &'static str,
    revision: &'static str,
) -> Result<TokioHost, HostError> {
    let on_publish = Rc::clone(slots);
    let on_clear = Rc::clone(slots);
    Ok(TokioHost::new()?
        .with_callback("exchange", async |_, _| Ok(Value::Null))
        .with_callback("publish", async move |_, _| {
            let mut slots = on_publish.borrow_mut();
            dispatch("copilot:cachePublish", &json!(generation), &mut |effect, _| {
                if effect == "generation" {
                    return Ok(json!(slots.generation));
                }
                slots.entry = json!({ "token": token, "revision": revision });
                Ok(Value::Null)
            })
            .map_err(fault)
        })
        .with_callback("clear", async move |_, _| {
            let mut slots = on_clear.borrow_mut();
            dispatch("copilot:cacheClear", &json!(generation), &mut |effect, _| {
                if effect == "generation" {
                    return Ok(json!(slots.generation));
                }
                slots.inflight = Value::Null;
                Ok(Value::Null)
            })
            .map_err(fault)
        }))
}

#[tokio::test(flavor = "current_thread")]
async fn configured_catalog_matches_typescript_discovery_count() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-http/connection.json"
    ))?;
    let discoveries = Rc::new(Cell::new(0));
    let leader = Rc::new(Cell::new(false));
    let (publication, _) = tokio::sync::watch::channel(false);
    let auth_header = fixture
        .pointer("/wire/0/1")
        .and_then(Value::as_str)
        .ok_or_else(|| io::Error::other("authorization recording"))?;
    let first = connection_host(catalog_host(&leader, &discoveries, &publication)?, auth_header)?;
    let second = connection_host(catalog_host(&leader, &discoveries, &publication)?, auth_header)?;
    let signal = AbortSignal::default();
    let plan = json!({ "operation": "configuredConnection", "count": 2 });
    tokio::try_join!(
        run_operation(&first, &signal, &plan),
        run_operation(&second, &signal, &plan)
    )?;
    let expected = fixture
        .get("trace")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("catalog recording"))?
        .iter()
        .filter(|entry| entry.as_str() == Some("discover:fixture"))
        .count();
    assert_eq!(discoveries.get(), expected);
    Ok(())
}

fn connection_host(catalog: TokioHost, authorization: &str) -> Result<TokioHost, HostError> {
    let auth = json!({ "headers": { "authorization": authorization } });
    let query = json!({ "query": { "fixture_key": "fixture-value" } });
    let schemes = [auth, query];
    let expected = json!(schemes);
    Ok(TokioHost::new()?
        .with_callback("scheme", async move |index, _| {
            let index = index.as_u64().and_then(|index| usize::try_from(index).ok());
            index
                .and_then(|index| schemes.get(index))
                .cloned()
                .ok_or_else(|| fault("invalid auth scheme index"))
        })
        .with_callback("mergeAuth", async move |schemes, _| {
            assert_eq!(schemes, expected);
            Ok(json!(false))
        })
        .with_callback("models", async move |_, signal| {
            run_operation(&catalog, &signal, &json!({ "operation": "configuredCatalog" })).await
        }))
}

fn catalog_host(
    leader: &Rc<Cell<bool>>,
    discoveries: &Rc<Cell<usize>>,
    publication: &tokio::sync::watch::Sender<bool>,
) -> Result<TokioHost, HostError> {
    let leaders = Rc::clone(leader);
    let discoveries = Rc::clone(discoveries);
    let publish = publication.clone();
    let follower = RefCell::new(Some(publication.subscribe()));
    Ok(TokioHost::new()?
        .with_callback("admit", async move |_, _| {
            let state = json!({ "inflight": leaders.get(), "now": 0 });
            dispatch("catalogAdmit", &state, &mut |effect, _| {
                if effect == "lead" {
                    leaders.set(true);
                }
                Ok(Value::Null)
            })
            .map_err(fault)
        })
        .with_callback("discover", async move |_, _| {
            discoveries.set(discoveries.get() + 1);
            tokio::task::yield_now().await;
            Ok(Value::Null)
        })
        .with_callback("follow", async move |_, _| {
            let Some(mut follower) = follower.borrow_mut().take() else {
                return Err(fault("duplicate follower"));
            };
            follower.wait_for(|ready| *ready).await.map_err(fault)?;
            Ok(json!(true))
        })
        .with_callback("finish", async move |outcome, _| {
            dispatch("catalogFinish", &json!([outcome, { "now": 0 }]), &mut |effect, _| {
                if effect == "publish" {
                    publish.send_replace(true);
                }
                Ok(Value::Null)
            })
            .map_err(fault)
        }))
}
