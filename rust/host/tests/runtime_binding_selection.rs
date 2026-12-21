use ai_agent_sdk::core::runtime::policy::{BindingPersistence, binding_persistence, preserve_runtime_backend};
use serde_json::{Value, json};
use std::{error::Error, io};

#[test]
fn replays_runtime_selection_from_typescript() -> Result<(), Box<dyn Error>> {
    let expected: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/loader-js-glue.json"
    ))?;
    let mut backend = None;
    let mut can_finalize = false;
    let mut encoded = None;
    let mut actual = vec![json!({
        "backend": null, "missingRuntime": "@alvin0/ai-agent-sdk-core requires a Rust runtime",
    })];
    for (request, incoming_finalizers, host_finalizers) in [
        (Some("wasm"), false, true),
        (Some("wasm"), true, true),
        (None, false, false),
        (Some("native"), false, true),
        (Some("wasm"), true, true),
    ] {
        if let Some(request) = request
            && !preserve_runtime_backend(backend)
        {
            backend = Some(request);
            can_finalize = incoming_finalizers;
            encoded = (request == "native").then_some("same original buffer");
        }
        let persistent = match binding_persistence(backend, can_finalize) {
            BindingPersistence::Available => true,
            BindingPersistence::Disabled => false,
            BindingPersistence::WithFinalizers => host_finalizers,
        };
        let mut row = json!({ "backend": backend, "persistent": persistent });
        let fields = row
            .as_object_mut()
            .ok_or_else(|| io::Error::other("missing fixture object"))?;
        if request.is_some() {
            fields.insert("installed".to_owned(), Value::Bool(true));
        }
        if let Some(value) = encoded {
            fields.insert("encoded".to_owned(), json!(value));
        }
        actual.push(row);
    }
    assert_eq!(actual, expected);
    Ok(())
}
