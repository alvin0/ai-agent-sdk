//! Model window decisions shared with upgrade-http-windows.spec.ts.
use ai_agent_sdk::{
    Error,
    runtime::http::{CatalogModel, ContextPolicies, ContextWindow, ModelContextPolicy},
};
use serde::Deserialize;
use serde_json::Value;

const MODEL: &str = "gpt-6-luna";
type Window = Result<Option<ContextWindow>, Error>;
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Expected {
    context: Option<Value>,
    message: Option<String>,
}

fn policy() -> ModelContextPolicy {
    ModelContextPolicy {
        default_context_window: 3000,
        max_context_window: Some(7000),
        standard_price_input_tokens: Some(4000),
    }
}

fn technical() -> CatalogModel {
    CatalogModel {
        context_window: Some(2000),
        default_context_window: Some(1500),
        max_context_window: Some(8000),
        ..CatalogModel::new(MODEL)
    }
}

fn apply(change: impl FnOnce(&mut CatalogModel), provider_override: Option<u32>) -> Window {
    let mut configured = CatalogModel::new(MODEL);
    change(&mut configured);
    let mut rules = ContextPolicies::default();
    rules.models.push(configured);
    rules.policies.insert(MODEL.into(), policy());
    rules.provider_override = provider_override;
    rules.resolve(&technical())
}

fn captured() -> ContextPolicies {
    let mut rules = ContextPolicies::default();
    rules.policies.insert(MODEL.into(), policy());
    let mut configured = CatalogModel::new(MODEL);
    configured.context_window = Some(6500);
    rules.models.push(configured);
    rules.provider_override = Some(4100);
    rules
}

fn samples() -> Vec<Window> {
    let defaults = ContextPolicies::default();
    let frozen = captured();
    let model = CatalogModel::new(MODEL);
    let partial = CatalogModel {
        max_context_window: Some(8000),
        ..model.clone()
    };
    vec![
        defaults.resolve(&model),
        defaults.resolve(&technical()),
        defaults.resolve(&partial),
        apply(|_| {}, None),
        apply(|_| {}, Some(4000)),
        apply(|_| {}, Some(4001)),
        apply(
            |m| {
                m.context_window = Some(5000);
                m.max_context_window = Some(6000);
                m.default_context_window = Some(3500);
            },
            Some(4100),
        ),
        apply(
            |m| {
                m.context_window = Some(5000);
                m.max_context_window = Some(9000);
                m.standard_price_input_tokens = Some(5000);
            },
            None,
        ),
        apply(|m| m.context_window = Some(0), None),
        apply(|m| m.default_context_window = Some(0), None),
        apply(|m| m.max_context_window = Some(0), None),
        apply(|m| m.standard_price_input_tokens = Some(0), None),
        apply(|m| m.context_window = Some(7001), None),
        apply(|m| m.default_context_window = Some(7001), Some(1000)),
        frozen.resolve(&model),
        frozen.resolve(&CatalogModel::new("other")),
    ]
}

#[test]
fn resolve_technical_and_pricing_limits_without_losing_their_priority() -> Test {
    let rows: Vec<Expected> = serde_json::from_str(include_str!("windows.json"))?;
    let actual = samples();
    assert_eq!(rows.len(), actual.len());
    for (i, (expected, result)) in rows.into_iter().zip(actual).enumerate() {
        match result {
            Ok(window) => {
                assert_eq!(expected.message, None, "unexpected success at {i}");
                assert_eq!(
                    window.map(serde_json::to_value).transpose()?,
                    expected.context,
                    "case {i}"
                );
            }
            Err(Error::Config { message }) => assert_eq!(Some(message), expected.message, "case {i}"),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[test]
fn a_direct_request_starts_without_provider_overrides() {
    let mut request = ai_agent_sdk::ModelRequest::new("openai", MODEL);
    assert_eq!(request.provider, "openai");
    assert_eq!(request.model, MODEL);
    assert!(request.context_window.is_none());
    assert!(request.max_tokens.is_none());
    assert!(request.reasoning_effort.is_none());
    assert!(request.tools.is_empty());
    assert!(request.messages.is_empty());
    request.context_window = Some(4096);
    assert_eq!(request.context_window, Some(4096));
}
