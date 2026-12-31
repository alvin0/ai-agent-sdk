//! Exercise provider setup, rollback and cleanup without Node.
use ai_agent_sdk::{
    Chunk, Error, Finish, ModelRequest, model_stream,
    runtime::{ModelRegistry, PluginError, ProviderPlugin, RegistryError},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;

fn echo(_: ModelRequest) -> impl futures_util::Stream<Item = Result<Chunk, Error>> + Send + 'static {
    model_stream([Chunk::Finish(Finish::Stop)])
}

#[derive(Clone, Default)]
struct Effects(Arc<Mutex<Vec<Value>>>);

impl Effects {
    fn push(&self, value: Value) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(value);
    }
}

fn attempt<T>(result: Result<T, PluginError>) -> Value {
    result.err().map_or(
        Value::Null,
        |error| json!({"code":error.code,"message":error.message,"pluginId":error.plugin_id}),
    )
}

fn providers(registry: &ModelRegistry) -> Vec<Value> {
    registry
        .providers()
        .into_iter()
        .map(|info| json!({"id":info.id,"name":info.name}))
        .collect()
}

fn publish(registry: &ModelRegistry, effects: Effects) -> Result<(Vec<Value>, Value), PluginError> {
    let mut plugin = ProviderPlugin::new("example", "Example");
    plugin.family = Some("offline".into());
    let mut registration = registry.install(plugin.clone(), |stage| {
        effects.push(json!("setup"));
        let first = stage.register(["a"], echo)?;
        let second = stage.register(["b"], echo)?;
        stage.dispose(&first);
        stage.replace(&second, ["a", "c"])?;
        let Err(error) = stage.replace(&first, ["z"]) else {
            return Err(RegistryError::setup("disposed stage was still usable"));
        };
        effects.push(json!({"code":error.code,"message":error.message}));
        stage.cleanup(move || {
            effects.push(json!("cleanup"));
            Ok(())
        });
        Ok(())
    })?;
    let snapshot = providers(registry);
    let duplicate = attempt(registry.install(plugin, |_| Err(RegistryError::setup("unexpected setup"))));
    registration.dispose()?;
    registration.dispose()?;
    Ok((snapshot, duplicate))
}

fn invalid(registry: &ModelRegistry, effects: &Effects) -> [Value; 3] {
    let check = |id: &str, label: &str, family: Option<String>| {
        let mut plugin = ProviderPlugin::new(id, label);
        plugin.family = family;
        attempt(registry.install(plugin, |_| {
            effects.push(json!("unexpected setup"));
            Ok(())
        }))
    };
    [
        check(" bad", "Label", None),
        check("x", "  ", None),
        check("x", "X", Some("bad ".into())),
    ]
}

#[test]
fn setup_publication_and_cleanup_match_typescript() -> Test {
    let registry = ModelRegistry::new();
    let effects = Effects::default();
    let capture = effects.clone();
    let _listener = registry.on_update(move |registry| {
        capture.push(json!(
            registry.providers().into_iter().map(|info| info.id).collect::<Vec<_>>()
        ));
    });
    let (published, duplicate) = publish(&registry, effects.clone())?;
    let invalid = invalid(&registry, &effects);
    let conflict = attempt(registry.install(ProviderPlugin::new("bad", "Bad"), |stage| {
        stage.register(["a"], echo)?;
        stage.register(["a"], echo)?;
        Ok(())
    }));
    let capture = effects.clone();
    let rollback = attempt(registry.install(ProviderPlugin::new("rollback", "Rollback"), |stage| {
        stage.register(["first", "live"], echo)?;
        registry.register(["live"], echo)?;
        stage.cleanup(move || {
            capture.push(json!("rollback"));
            Ok(())
        });
        Ok(())
    }));
    let capture = effects.clone();
    let mut cleanup = registry.install(ProviderPlugin::new("cleanup", "Cleanup"), |stage| {
        stage.register(["last"], echo)?;
        stage.cleanup(move || {
            capture.push(json!("failing cleanup"));
            Err("offline".to_owned())
        });
        Ok(())
    })?;
    let release = attempt(cleanup.dispose());
    let repeated = attempt(cleanup.dispose());
    let effects = effects.0.lock().map_err(|_| "listener failed")?;
    let report = json!({"providers":published,"duplicate":duplicate,"invalid":invalid,"conflict":conflict,
        "rollback":rollback,"release":release,"repeated":repeated,"effects":*effects,"retained":providers(&registry)});
    let expected: Value = serde_json::from_str(include_str!("plugin_registry.json"))?;
    assert_eq!(report, expected);
    Ok(())
}

#[test]
fn a_staged_adapter_can_release_and_reclaim_the_same_route() -> Test {
    use ai_agent_sdk::runtime::ProviderInfo;
    let expected: Value = serde_json::from_str(include_str!("provider_release.json"))?;
    let route = |name: &str| ProviderInfo {
        id: "x".into(),
        name: name.into(),
    };
    for case in ["release", "reclaim", "empty", "conflict"] {
        let registry = ModelRegistry::new();
        let result = registry.install(ProviderPlugin::new("p", "Fixture"), |stage| {
            let initial = if case == "empty" { vec![] } else { vec![route("first")] };
            let handle = stage.register(initial, echo)?;
            if case != "conflict" {
                stage.replace(&handle, Vec::<String>::new())?;
            }
            if case == "reclaim" {
                stage.replace(&handle, [route("first")])?;
            } else {
                stage.register([route("next")], echo)?;
            }
            Ok(())
        });
        let recorded = expected.get(case).ok_or("missing case")?;
        if recorded.get("code").is_some() {
            assert!(result.is_err());
            assert!(registry.providers().is_empty());
        } else {
            let mut installed = result?;
            let routes = registry.providers();
            let [only] = routes.as_slice() else {
                return Err("expected one active route".into());
            };
            assert_eq!(only.id, "x");
            assert_eq!(recorded.get(&only.name), Some(&json!(1)));
            assert!(registry.resolve("x").is_some());
            installed.dispose()?;
            assert!(registry.providers().is_empty());
        }
    }
    Ok(())
}
