//! A loopback exchange sees the route, selected model and call overlays in that order.
mod provider_peer;
use ai_agent_sdk::{
    Model, ModelRequest, ProviderOptions,
    runtime::http::{CatalogModel, HttpModel, OpenAi, ProviderConfig},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use tokio::{net::TcpListener, time::timeout};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const MODEL: &str = "gpt-6-luna";

fn route(root: String) -> ProviderConfig {
    let mut config = ProviderConfig::new(OpenAi::default());
    config.base_url = Some(root);
    config.allow_insecure_http = true;
    config.base_headers = Some(BTreeMap::from([
        ("accept".into(), "text/event-stream".into()),
        ("content-type".into(), "application/json".into()),
        ("X-Base".into(), "yes".into()),
    ]));
    config.headers.insert("X-Layer".into(), "route".into());
    config.headers.insert("X-Route".into(), "enabled".into());
    config.query = vec![("group".into(), "a / b?".into()), ("label".into(), "ß".into())];
    config.body.insert(
        "data".into(),
        json!({"route":true,"text":"route","erase":true,"list":[1]}),
    );
    config.body.insert("instructions".into(), json!("route"));
    let mut row = CatalogModel::new(MODEL);
    row.headers.insert("x-layer".into(), "model".into());
    row.body
        .insert("data".into(), json!({"text":"model","erase":null,"list":[2,3]}));
    row.body.insert("instructions".into(), Value::Null);
    config.models.push(row);
    config
}

async fn serve(listener: TcpListener) -> Test<Vec<Value>> {
    let mut calls = Vec::new();
    for _ in 0..3 {
        let (mut peer, _) = listener.accept().await?;
        let request = provider_peer::request(&mut peer).await?;
        let headers = ["x-base", "x-layer", "x-route"].map(|key| request.headers.get(key));
        calls.push(json!({"path":request.path,"data":request.body.get("data"),
            "instructions":request.body.get("instructions"),"headers":headers}));
        let end = json!({"type":"response.completed","response":{"id":"fixture","status":"completed","output":[]}});
        provider_peer::reply(peer, 200, &format!("data: {end}\n\n")).await?;
    }
    Ok(calls)
}

async fn run(model: &HttpModel) -> Test {
    for (name, extra) in [(MODEL, false), (MODEL, true), ("other", false)] {
        let mut request = ModelRequest::new("openai", name);
        if extra {
            let mut options = ProviderOptions::default();
            options.headers.insert("X-Layer".into(), "agent".into());
            options.body.insert("data".into(), json!({"text":"agent","extra":1}));
            request.provider_options = Some(options.into());
        }
        let mut stream = model.stream(request);
        while let Some(chunk) = stream.next().await {
            chunk?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn configured_layers_follow_the_typescript_request() -> Test {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let config = route(format!("http://{}/v1", listener.local_addr()?));
    let model = HttpModel::named(config, || async { Ok("fixture".into()) })?;
    let (_, report) = timeout(Duration::from_secs(5), async {
        tokio::try_join!(run(&model), serve(listener))
    })
    .await??;
    let expected: Vec<Value> = serde_json::from_str(include_str!("http_layers.json"))?;
    assert_eq!(report, expected);
    Ok(())
}
