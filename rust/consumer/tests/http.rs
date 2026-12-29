//! The independent consumer must link and exercise the real HTTP transport.
mod loopback;
use ai_agent_sdk::{
    Agent, Runtime,
    runtime::http::{HttpModel, ModelProtocol},
};
use serde_json::json;
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

#[tokio::test]
async fn standalone_http_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let path = "/v1/chat/completions";
    let url = format!("http://{}{path}", server.local_addr()?);
    let provider = HttpModel::for_protocol(ModelProtocol::ChatCompletions, &url, || async { Ok("local".into()) })?;
    let runtime = Runtime::builder().model_provider("local", provider).build()?;
    let agent = Agent::builder("client").model("local", "gpt-6-luna").build()?;
    let mut session = runtime.session(&agent).open()?;
    let peer = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await?;
        let body = loopback::request(&mut socket, path).await?;
        assert_eq!(body.get("model"), Some(&json!("gpt-6-luna")));
        assert!(body.to_string().contains("hello"));
        let data = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"ok\"}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2,\"total_tokens\":5}}\n\n",
            "data: [DONE]\n\n",
        );
        loopback::reply(socket, data).await
    });
    let bound = Duration::from_secs(10);
    let reply = timeout(bound, session.run("hello")).await?;
    timeout(bound, peer).await???;
    assert_eq!(reply?.text, "ok");
    runtime.close(bound).await;
    Ok(())
}
