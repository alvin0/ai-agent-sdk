//! A store decides whether to accept a versioned write after caller cancellation.
use ai_agent_sdk::{
    Cancel,
    login::{CodexFile, CodexLogin, CredentialStore, LoginError, LoginRecord},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::mpsc,
    time::{Duration, timeout},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
struct Writer {
    initial: CodexFile,
    observed: mpsc::UnboundedSender<Value>,
}

impl CredentialStore<CodexFile> for Writer {
    fn id(&self) -> &str {
        "offline"
    }
    async fn read(&self, _: Cancel) -> Result<Option<LoginRecord<CodexFile>>, LoginError> {
        Ok(Some(LoginRecord {
            value: self.initial.clone(),
            revision: "r0".into(),
        }))
    }
    async fn commit(&self, value: CodexFile, expected: Option<String>, signal: Cancel) -> Result<String, LoginError> {
        assert_eq!(expected.as_deref(), Some("r0"));
        let aborted = signal.reason().is_some();
        let saved = if aborted { &self.initial } else { &value };
        let doc = json!(saved);
        let trace = json!({"writes":[aborted],"saved":doc.pointer("/tokens/refresh_token")});
        self.observed
            .send(trace)
            .map_err(|_| LoginError::host("test disconnected"))?;
        if aborted {
            return Err(LoginError::host("writer stopped"));
        }
        Ok("r1".into())
    }
}

async fn cancel_during_rotation() -> Test<Value> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let (observed, mut events) = mpsc::unbounded_channel();
    let initial = serde_json::from_value(json!({
        "loginId":"fake-login",
        "tokens":{"id_token":"fake-id","access_token":"fake-access","refresh_token":"fake-old"}
    }))?;
    let client = CodexLogin::with_store(Writer { initial, observed })
        .issuer(&format!("http://{}", listener.local_addr()?))?
        .client_id("offline");
    let mut work = Box::pin(client.refresh());
    let (mut peer, _) = tokio::select! {
        socket=listener.accept()=>socket?,
        _=work.as_mut()=>return Err("refresh ended before request".into()),
    };
    let mut line = String::new();
    BufReader::new(&mut peer).read_line(&mut line).await?;
    assert_eq!(line, "POST /oauth/token HTTP/1.1\r\n");
    drop(work);
    let body = json!({"access_token":"fake-next","refresh_token":"fake-next"}).to_string();
    let head = format!(
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    peer.write_all(head.as_bytes()).await?;
    peer.write_all(body.as_bytes()).await?;
    Ok(events.recv().await.ok_or("writer closed")?)
}

#[tokio::test]
async fn cancelled_refresh_passes_the_aborted_signal_to_the_writer() -> Test {
    let expected: Value = serde_json::from_str(include_str!("versioned_signal.json"))?;
    let actual = timeout(Duration::from_secs(5), cancel_during_rotation()).await??;
    assert_eq!(actual, expected);
    Ok(())
}
