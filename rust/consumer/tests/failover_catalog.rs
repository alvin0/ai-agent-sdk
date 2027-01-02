//! Logical catalog identity, retained defaults and private provider sessions.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Error, Finish, Model, ModelRequest, ModelStream, Runtime,
    runtime::{
        FailoverMember, FailoverModel, FailoverProvider, FailoverProviderMember, ModelDiscovery, ProviderPlugin,
        ResolvedModelInfo,
    },
};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Cases {
    cases: Vec<Scenario>,
    plugin: Value,
    metadata: Value,
    policy: Value,
    cleanup: Value,
    #[serde(rename = "override")]
    selection: Value,
}

#[derive(Deserialize)]
struct Scenario {
    state: String,
    list: Value,
    resolved: Value,
    trace: Vec<String>,
}

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<String>>>);
impl Trace {
    fn push(&self, msg: String) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(msg);
    }
    fn rows(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

struct Member(Trace, String);
impl Model for Member {
    fn list_models(&self, provider: String, _: Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        self.0.push(format!("list {provider}"));
        let state = self.1.clone();
        Box::pin(async move {
            match state.as_str() {
                "error" => Err(Error::model("SERVER", "offline")),
                "empty" => Ok(Vec::new()),
                _ => {
                    let mut entry = ResolvedModelInfo::new(provider, "m");
                    entry.model.name = "listed".into();
                    entry.max_output_tokens = Some(32);
                    Ok(vec![entry])
                }
            }
        })
    }

    fn resolve_model(&self, provider: String, model: String, _: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        self.0.push(format!("resolve {provider}/{model}"));
        let fail = self.1 == "error";
        Box::pin(async move {
            if fail {
                return Err(Error::model("SERVER", format!("unknown {provider}")));
            }
            let mut entry = ResolvedModelInfo::new(provider, &model);
            entry.model.name = format!("resolved {model}");
            entry.max_output_tokens = Some(12);
            entry.default_max_tokens = Some(8);
            if model == "wire" {
                use ai_agent_sdk::runtime::{Reasoning, ReasoningEffortId, ReasoningEffortInfo};
                let id = ReasoningEffortId::from("steady");
                entry.reasoning = Some(Reasoning {
                    efforts: vec![ReasoningEffortInfo {
                        id,
                        name: "Steady".into(),
                        description: None,
                    }],
                });
            }
            Ok(entry)
        })
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.0.push(format!("stream {}/{}", request.provider, request.model));
        if let Some(effort) = request.reasoning_effort {
            self.0.push(format!("effort {effort}"));
        }
        ModelStream::new(stream::iter([
            Ok(Chunk::text_start(0)),
            Ok(Chunk::delta(0, "ok")),
            Ok(Chunk::text_end(0, "ok")),
            Ok(Chunk::Finish(Finish::Stop)),
        ]))
    }
}

fn observed<T: serde::Serialize>(result: Result<T, Error>) -> Result<Value, Error> {
    match result {
        Ok(value) => Ok(json!(value)),
        Err(Error::Model { message, .. }) => Ok(json!(message)),
        Err(error) => Err(error),
    }
}

#[tokio::test]
async fn resolve_last_failure_and_first_non_empty_catalog() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("failover_catalog.json"))?;
    for row in cases.cases {
        let trace = Trace::default();
        let state = row.state.as_str();
        let last = if state == "empty" { "ok" } else { state };
        let model = FailoverModel::new([
            FailoverMember::new("a", Member(trace.clone(), "error".into())),
            FailoverMember::new("b", Member(trace.clone(), state.into())).model("private"),
            FailoverMember::new("c", Member(trace.clone(), last.into())),
        ])?;
        let cancel = Cancel::new();
        if state == "cancel" {
            cancel.cancel("stop")
        }
        let list = model.list_models("public".into(), cancel.clone()).await;
        let resolved = model.resolve_model("public".into(), "alias".into(), cancel).await;
        assert_eq!(observed(list)?, row.list);
        assert_eq!(observed(resolved)?, row.resolved);
        assert_eq!(trace.rows(), row.trace);
    }
    Ok(())
}

fn plugin(id: &'static str, state: &'static str, trace: Trace) -> FailoverProviderMember {
    FailoverProviderMember::new(ProviderPlugin::new(id, id), move |registrar| {
        trace.push(format!("setup {id}"));
        registrar.register(["private"], Member(trace.clone(), state.into()))?;
        registrar.cleanup(move || {
            trace.push(format!("drop {id}"));
            Ok(())
        });
        Ok(())
    })
}

#[tokio::test]
async fn private_members_prepare_the_pinned_model_and_close_in_reverse() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("failover_catalog.json"))?;
    let trace = Trace::default();
    let plugin = FailoverProvider::new("pool")
        .display_name("Pool")
        .default_model("alias")
        .member(plugin("first", "error", trace.clone()))
        .member(plugin("second", "ok", trace.clone()).model("pinned"));
    let runtime = Runtime::builder().failover_provider(plugin).build()?;
    let target = runtime.default_model("pool")?;
    let agent = Agent::builder("a")
        .model(&target.provider, &target.id)
        .instructions("go")
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let result = session.run("go").await?;
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(
        json!({"routes":runtime.providers(), "model":target,"text":result.text,"trace":trace.rows()}),
        cases.plugin
    );
    Ok(())
}

#[tokio::test]
async fn provider_only_invocation_uses_its_own_default() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("failover_catalog.json"))?;
    let trace = Trace::default();
    let runtime = Runtime::builder()
        .model_provider("a", Member(trace.clone(), "ok".into()))
        .default_model("a", "one")
        .model_provider("b", Member(trace.clone(), "ok".into()))
        .default_model("b", "two")
        .model_provider("c", Member(trace.clone(), "ok".into()))
        .build()?;
    let agent = Agent::builder("a")
        .model("a", "one")
        .effort("steady")
        .instructions("go")
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let mut runs = Vec::new();
    for provider in ["b", "c", "a"] {
        let text = match session.stream("go").with_provider(provider) {
            Ok(run) => run.finish().await?.text,
            Err(Error::Model { message, .. }) => message,
            Err(error) => return Err(error.into()),
        };
        runs.push(text);
    }
    assert_eq!(json!({"trace":trace.rows(),"runs":runs}), cases.selection);
    Ok(())
}

#[tokio::test]
async fn registry_validates_rebased_metadata_and_enforces_the_final_byte_limit() -> Test {
    use ai_agent_sdk::runtime::{CatalogLimits, ModelDefaults, ModelRegistry};
    let cases: Cases = serde_json::from_str(include_str!("failover_catalog.json"))?;
    let mut rows = Vec::new();
    for (context_window, bytes) in [(None, None), (Some(900), None), (None, Some(30))] {
        let mut limits = CatalogLimits::default();
        if let Some(bytes) = bytes {
            limits.bytes = bytes;
        }
        let registry = ModelRegistry::with_defaults(
            limits,
            ModelDefaults {
                context_window,
                ..ModelDefaults::default()
            },
        )?;
        let alias =
            FailoverModel::new([FailoverMember::new("inner", Member(Trace::default(), "ok".into())).model("wire")])?;
        let _registration = registry.register(["route"], alias)?;
        let model = registry.resolve_model_info("route", "alias", Cancel::new()).await;
        rows.push(match model {
            Ok(model) => json!(model),
            Err(Error::Model { code, message, .. }) => json!([code, message]),
            Err(error) => return Err(error.into()),
        });
    }
    assert_eq!(json!(rows), cases.metadata);
    Ok(())
}

#[test]
fn public_label_and_default_cooldowns_match_the_stream_policy() -> Test {
    use ai_agent_sdk::runtime::{FAILOVER_POLICY, FailoverPolicy, default_failover_cooldown, default_should_failover};
    let cases: Cases = serde_json::from_str(include_str!("failover_catalog.json"))?;
    let defaults: std::collections::BTreeMap<_, _> = FAILOVER_POLICY.into_iter().collect();
    let rows = ["SERVER", "AUTH", "ABORTED", "INVALID_REQUEST", "RATE_LIMIT", "QUOTA"].map(|code| {
        json!([
            code,
            default_should_failover(code),
            default_failover_cooldown(code, None).as_millis()
        ])
    });
    let adapter = FailoverModel::with_policy(
        [FailoverMember::new("a", Member(Trace::default(), "ok".into())).id("slot")],
        FailoverPolicy::new().display_name("Pool"),
    )?;
    let public = adapter.provider_info("public");
    assert_eq!(json!({"rows":rows,"defaults":defaults,"provider":public}), cases.policy);
    Ok(())
}

#[test]
fn a_missing_private_route_unwinds_every_successful_setup() -> Test {
    let trace = Trace::default();
    let plugin = FailoverProvider::new("pool")
        .routes(["one", "two"])
        .default_target(ai_agent_sdk::runtime::ModelTarget::new("one", "alias"))
        .policy(ai_agent_sdk::runtime::FailoverPolicy::new())
        .member(plugin("first", "ok", trace.clone()).id("left"))
        .member(plugin("second", "ok", trace.clone()).route("missing"));
    assert!(Runtime::builder().failover_provider(plugin).build().is_err());
    assert_eq!(
        trace.rows(),
        ["setup first", "setup second", "drop second", "drop first"]
    );
    Ok(())
}

fn cleanup_member(id: &'static str, log: Trace) -> FailoverProviderMember {
    FailoverProviderMember::new(ProviderPlugin::new(id, id), move |reg| {
        reg.register(["private"], Member(log.clone(), "ok".into()))?;
        reg.cleanup(move || {
            log.push(id.to_owned());
            if id == "a" {
                return Err("no cleanup".into());
            }
            Ok(())
        });
        Ok(())
    })
}

#[tokio::test]
async fn concurrent_close_publishes_one_cleanup_failure_and_still_releases_both_members() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("failover_catalog.json"))?;
    let trace = Trace::default();
    let mut plugin = FailoverProvider::new("pool");
    for id in ["a", "b"] {
        plugin = plugin.member(cleanup_member(id, trace.clone()));
    }
    let runtime = Runtime::builder().failover_provider(plugin).build()?;
    let (a, b) = tokio::join!(runtime.close(Duration::ZERO), runtime.close(Duration::from_secs(2)));
    let results = [a, b].map(|report| {
        report
            .components
            .iter()
            .map(|row| {
                json!({
                    "kind":row.kind,"id":row.id,"status":row.status,"error":row.error.is_some()
                })
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(json!({"results":results,"trace":trace.rows()}), cases.cleanup);
    Ok(())
}
