//! A mixed catalog must keep provider order even when the default is Chat.
mod provider_peer;
use ai_agent_sdk::{
    Model, ModelRequest,
    runtime::http::{CatalogModel, HttpModel, OpenAi, OpenAiApi, OpenAiChat, OpenAiDualApiAdapter, ProviderConfig},
};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    time::{Duration, timeout},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn side(mut config: ProviderConfig, root: &str, ids: &[&str]) -> Test<HttpModel> {
    config.base_url = Some(root.to_owned());
    config.models = ids.iter().map(|id| CatalogModel::new(*id)).collect();
    Ok(HttpModel::named(config, || async { Ok("fixture".into()) })?)
}

async fn calls(listener: TcpListener) -> Test<Vec<String>> {
    let mut paths = vec![];
    for _ in 0..4 {
        let (mut peer, _) = listener.accept().await?;
        let request = provider_peer::request(&mut peer).await?;
        assert!(request.headers.contains_key("authorization"));
        assert!(request.body.get("model").is_some());
        paths.push(request.path);
        provider_peer::reply(peer, 400, r#"{"error":{"message":"offline"}}"#).await?;
    }
    Ok(paths)
}

async fn sample(default_api: OpenAiApi) -> Test<Value> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let root = format!("http://{}/v1", listener.local_addr()?);
    let mut responses = vec!["gpt-6-luna"];
    let mut chat = vec!["chat"];
    match default_api {
        OpenAiApi::Responses => responses.insert(0, "default"),
        OpenAiApi::ChatCompletions => chat.push("default"),
    }
    let model = OpenAiDualApiAdapter::new(
        side(ProviderConfig::new(OpenAi::default()), &root, &responses)?,
        side(ProviderConfig::new(OpenAiChat::default()), &root, &chat)?,
        default_api,
    );
    let dispatch = async {
        for id in ["chat", "gpt-6-luna", "default", "unlisted"] {
            let mut stream = model.stream(ModelRequest::new("openai", id));
            assert!(stream.next().await.ok_or("missing error")?.is_err());
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let (paths, ()) = tokio::try_join!(calls(listener), dispatch)?;
    let listed = model.catalog().iter().map(|row| &row.id).collect::<Vec<_>>();
    let snapshot = model.model_catalog("openai");
    let models = snapshot.models.iter().map(|row| &row.id).collect::<Vec<_>>();
    Ok(json!({"calls":paths,"listed":listed,"models":models,"state":snapshot.state,"revision":snapshot.revision}))
}

#[tokio::test]
async fn model_routing_and_both_defaults_match_typescript() -> Test {
    let expected: Value = serde_json::from_str(include_str!("openai_mixed.json"))?;
    let first = timeout(Duration::from_secs(10), sample(OpenAiApi::Responses)).await??;
    let second = timeout(Duration::from_secs(10), sample(OpenAiApi::ChatCompletions)).await??;
    assert_eq!(json!([first, second]), expected);
    Ok(())
}
