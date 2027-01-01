//! Sparse protocols may opt into runtime JSON validation, before a socket is opened.
mod provider_peer;
use ai_agent_sdk::{
    Chunk, Error, Finish, Model, ModelRequest, NativeTool,
    runtime::http::{HttpModel, SseEvent, WireProtocol, WireRequest, WireTranslator},
};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Echo(Value, usize);
struct Decoder;

impl WireProtocol for Echo {
    fn id(&self) -> &str {
        "bounded-echo"
    }
    fn prepare(&self, _: &ModelRequest) -> Result<WireRequest, Error> {
        WireRequest::runtime_json(&self.0, self.1, || Decoder)
    }
}

impl WireTranslator for Decoder {
    fn push(&mut self, event: SseEvent) -> Result<Vec<Chunk>, Error> {
        Ok(vec![
            Chunk::delta(0, event.data.len().to_string()),
            Chunk::Finish(Finish::Stop),
        ])
    }
    fn finish(&mut self) -> Result<Vec<Chunk>, Error> {
        Ok(vec![])
    }
}

async fn evaluate(value: Value, max: usize, image: bool) -> Test<Value> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let model = HttpModel::custom(&format!("http://{}/echo", listener.local_addr()?), Echo(value, max))?;
    let mut request = ModelRequest::new("bounded-echo", "fixture");
    if image {
        request.native_tools = vec![NativeTool::ImageGeneration(Default::default())].into();
    }
    let mut stream = model.stream(request);
    let mut sends = 0;
    let item = tokio::select! {
        socket=listener.accept()=>{
            sends+=1;
            let (mut peer,_)=socket?;
            let data=provider_peer::request(&mut peer).await?;
            assert_eq!(data.path,"/echo");
            assert_eq!(data.body,json!({}));
            assert!(data.headers.contains_key("accept"));
            provider_peer::reply(peer,200,&format!("data: {}\n\n","a".repeat(1_048_577))).await?;
            stream.next().await
        }
        result=stream.next()=>result,
    };
    match item.ok_or("missing event")? {
        Ok(Chunk::Delta { text, .. }) => Ok(json!({"sends":sends,"size":text})),
        Err(Error::Model { code, message, .. }) if sends == 0 => {
            Ok(json!({"sends":sends,"code":code,"message":message}))
        }
        Err(Error::Model { code, .. }) => Ok(json!({"sends":sends,"code":code})),
        _ => Err("expected text or a bound error".into()),
    }
}

#[tokio::test]
async fn runtime_bounds_match_typescript() -> Test {
    let expected: Value = serde_json::from_str(include_str!("runtime_wire_bounds.json"))?;
    let mut nested = json!({});
    for _ in 0..70 {
        nested = json!({"nested":nested});
    }
    let actual = timeout(Duration::from_secs(10), async {
        Ok::<_, Box<dyn std::error::Error>>(json!([
            evaluate(json!({"value":"large"}), 8, false).await?,
            evaluate(nested, 4096, false).await?,
            evaluate(json!({}), 8, false).await?,
            evaluate(json!({}), 8, true).await?,
        ]))
    })
    .await??;
    assert_eq!(actual, expected);
    Ok(())
}
