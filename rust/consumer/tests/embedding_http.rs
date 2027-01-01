//! Replay the OpenAI and Gemini embedding adapters against a loopback HTTP peer.
#[path = "provider_peer/read.rs"]
mod provider_peer;
use ai_agent_sdk::embedding::{Cancel, EmbeddingBatch, EmbeddingEndpoint, HttpEmbedding, Item, Purpose, Truncation};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{io::AsyncWriteExt, net::TcpListener, time::timeout};
type Test = Result<(), Box<dyn std::error::Error>>;

fn batch(data: &Value, model: &str, purpose: Purpose, truncation: Truncation) -> Result<EmbeddingBatch, String> {
    let items = data
        .as_array()
        .ok_or("missing items")?
        .iter()
        .map(|item| {
            let index = item.get("index")?.as_u64()?.try_into().ok()?;
            let text = item.pointer("/contentParts/0/text")?.as_str()?;
            Some(Item {
                index,
                text: Arc::from(text),
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("invalid item")?;
    Ok(EmbeddingBatch {
        model: Arc::from(model),
        items,
        purpose,
        truncation,
        dimensions: Some(2),
        cancel: Cancel::default(),
    })
}

async fn peer(listener: TcpListener, row: &Value, root: &str, sent: &AtomicUsize) -> Test {
    let sends = row.get("sends").and_then(Value::as_array).ok_or("sends")?;
    let replies = row.get("replies").and_then(Value::as_array).ok_or("replies")?;
    for (expected, reply) in sends.iter().zip(replies) {
        let (mut socket, _) = listener.accept().await?;
        let mut request = provider_peer::request(&mut socket).await?;
        sent.fetch_add(1, Ordering::SeqCst);
        assert_eq!(expected.get("method"), Some(&json!("POST")));
        assert_eq!(expected.get("url"), Some(&json!(format!("{root}{}", request.path))));
        request.headers.remove("host");
        request.headers.remove("content-length");
        assert_eq!(expected.get("headers"), Some(&json!(request.headers)));
        let body: Value = serde_json::from_str(expected.get("body").and_then(Value::as_str).ok_or("body")?)?;
        assert_eq!(request.body, body);
        let body = reply.get("body").ok_or("response")?.to_string();
        let status = reply.get("status").ok_or("status")?;
        let head = format!(
            concat!(
                "HTTP/1.1 {} Fixture\r\nContent-Type: application/json\r\n",
                "X-Request-Id: offline-42\r\nConnection: close\r\nContent-Length: {}\r\n\r\n"
            ),
            status,
            body.len()
        );
        socket.write_all(head.as_bytes()).await?;
        socket.write_all(body.as_bytes()).await?;
        socket.shutdown().await?;
    }
    Ok(())
}

async fn exercise(client: HttpEmbedding, row: &Value, items: &Value, roots: (&str, &str)) -> Test {
    let model = row.get("model").and_then(Value::as_str).ok_or("model")?;
    let expected = row.get("responses").and_then(Value::as_array).ok_or("responses")?;
    for (index, reply) in expected.iter().enumerate() {
        let purpose = if index == 1 {
            Purpose::RetrievalQuery
        } else {
            Purpose::RetrievalDocument
        };
        let actual = match client.send(batch(items, model, purpose, Truncation::Reject)?).await {
            Ok(result) => {
                let vectors = result
                    .batch
                    .vectors
                    .iter()
                    .map(|v| {
                        assert!(!v.truncated);
                        json!({"index":v.index,"values":v.values})
                    })
                    .collect::<Vec<_>>();
                let mut result_json = json!({"vectors":vectors,"providerRequestId":result.provider_request_id});
                if let Some(usage) = result.batch.usage {
                    let map = result_json.as_object_mut().ok_or("missing response")?;
                    map.insert(
                        "usage".into(),
                        json!({"inputTokens":usage.input_tokens,"totalTokens":usage.total_tokens}),
                    );
                }
                result_json
            }
            Err(error) => {
                if index == 1 {
                    assert_eq!(error.status, Some(401));
                }
                assert!(!error.retryable);
                json!({"code":error.code,"message":error.message.replace(roots.0,roots.1)})
            }
        };
        assert_eq!(&actual, reply);
    }
    let truncation = batch(items, model, Purpose::RetrievalQuery, Truncation::Allow)?;
    let error = client.send(truncation).await.err().ok_or("unexpected truncation")?;
    assert_eq!(
        row.get("truncation"),
        Some(&json!({"code":error.code,"message":error.message}))
    );
    Ok(())
}

async fn scenario(value: &Value, provider: &str, mut endpoint: EmbeddingEndpoint) -> Test {
    let row = value.get(provider).ok_or("missing provider")?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let root = endpoint
        .default_root()
        .strip_suffix("/v1")
        .or_else(|| endpoint.default_root().strip_suffix("/v1beta"))
        .ok_or("missing root")?;
    endpoint.base_url = Some(endpoint.default_root().replacen(root, &origin, 1));
    endpoint.headers.insert("x-test".into(), "fixture".into());
    let sent = Arc::new(AtomicUsize::new(0));
    let resolutions = Arc::new(Mutex::new(Vec::new()));
    let (count, calls) = (sent.clone(), resolutions.clone());
    let client = HttpEmbedding::new(endpoint, move || {
        calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(count.load(Ordering::SeqCst));
        async { Ok("offline".into()) }
    })?;
    let tasks = async {
        tokio::try_join!(
            peer(listener, row, root, &sent),
            exercise(client, row, value.get("items").ok_or("items")?, (&origin, root))
        )?;
        Test::Ok(())
    };
    timeout(Duration::from_secs(5), tasks).await??;
    assert_eq!(
        row.get("resolutions"),
        Some(&json!(*resolutions.lock().map_err(|_| "log")?))
    );
    Ok(())
}

#[tokio::test]
async fn batches_match_the_typescript_adapters() -> Test {
    batches(serde_json::from_str(include_str!("embedding_http.json"))?).await
}

#[tokio::test]
async fn extensions_inside_embedding_records_are_ignored() -> Test {
    let mut value: Value = serde_json::from_str(include_str!("embedding_http.json"))?;
    for path in ["/openai/replies/0/body/data/0", "/gemini/replies/0/body/embeddings/0"] {
        let row = value
            .pointer_mut(path)
            .and_then(Value::as_object_mut)
            .ok_or("expected response")?;
        row.insert(
            "unused".into(),
            (0..200).fold(Value::Null, |inner, _| Value::Array(vec![inner])),
        );
    }
    batches(value).await
}

async fn batches(mut value: Value) -> Test {
    for provider in ["openai", "gemini"] {
        let path = format!("/{provider}/responses/0/vectors");
        let rows = value
            .pointer_mut(&path)
            .and_then(Value::as_array_mut)
            .ok_or("vectors")?;
        for row in rows {
            let values = row.get_mut("values").ok_or("coordinates")?;
            *values = json!(serde_json::from_value::<Vec<f64>>(values.clone())?);
        }
    }
    let mut openai = EmbeddingEndpoint::openai();
    openai.organization = Some("offline-org".into());
    openai.project = Some("offline-project".into());
    scenario(&value, "openai", openai).await?;
    scenario(&value, "gemini", EmbeddingEndpoint::gemini()).await
}

#[tokio::test]
async fn runtime_reorders_http_vectors_and_accounts_once() -> Test {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let data: Value = serde_json::from_str(include_str!("embedding_http.json"))?;
    let wire = json!({
        "sends":[data.pointer("/openai/sends/0").ok_or("request")?],
        "replies":[data.pointer("/openai/replies/0").ok_or("response")?],
    });
    let mut options = EmbeddingEndpoint::openai();
    options.organization = Some("offline-org".into());
    options.project = Some("offline-project".into());
    options.base_url = Some(format!("http://{}/v1", listener.local_addr()?));
    options.headers.insert("x-test".into(), "fixture".into());
    let client = HttpEmbedding::new(options, || async { Ok("offline".into()) })?;
    let runtime = ai_agent_sdk::Runtime::builder()
        .embedding_provider("openai", client)
        .build()?;
    let name = data.pointer("/openai/model").and_then(Value::as_str).ok_or("model")?;
    let model = runtime.embedding_model("openai", name)?;
    let count = AtomicUsize::new(0);
    let (sent, reply) = timeout(Duration::from_secs(5), async {
        tokio::join!(
            peer(listener, &wire, "https://api.openai.com", &count),
            model.embed_many(["hello", "é🦋"], Purpose::RetrievalDocument)
        )
    })
    .await?;
    sent?;
    let reply = reply?;
    assert_eq!(reply.vectors, [vec![3.0, 4.0], vec![5.0, 12.0]]);
    assert_eq!(reply.usage.provider_attempts, 1);
    assert_eq!(reply.usage.inputs_from_provider, 2);
    assert_eq!(reply.usage.tokens.ok_or("missing tokens")?.input_tokens, Some(13));
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    Ok(())
}
