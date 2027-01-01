//! An application write continues after its reader abandons an OAuth operation.
mod oauth_peer;
use ai_agent_sdk::{
    Cancel,
    login::{BrowserOptions, CodexFile, CodexLogin, CredentialStore, LoginError, LoginRecord},
};
use oauth_peer::Trace;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::{Mutex, Notify},
    time::{Duration, sleep, timeout},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct State {
    record: Option<LoginRecord<CodexFile>>,
    signals: Vec<bool>,
}
struct Writes {
    hold: bool,
    state: Mutex<State>,
    entered: Notify,
    release: Notify,
    done: Notify,
}
#[derive(Clone)]
struct Store(Arc<Writes>);

impl CredentialStore<CodexFile> for Store {
    fn id(&self) -> &str {
        "fixture"
    }
    async fn read(&self, _: Cancel) -> Result<Option<LoginRecord<CodexFile>>, LoginError> {
        Ok(self.0.state.lock().await.record.clone())
    }

    async fn commit(&self, value: CodexFile, expected: Option<String>, signal: Cancel) -> Result<String, LoginError> {
        let first = {
            let mut state = self.0.state.lock().await;
            state.signals.push(signal.reason().is_some());
            state.signals.len() == 1
        };
        if first {
            self.0.entered.notify_one();
            if self.0.hold {
                self.0.release.notified().await;
            }
            sleep(Duration::from_millis(1)).await;
        }
        let mut state = self.0.state.lock().await;
        let current = state.record.as_ref().map(|r| &r.revision);
        let result = if current == expected.as_ref() {
            state.record = Some(LoginRecord {
                value,
                revision: "updated".into(),
            });
            Ok("updated".into())
        } else {
            Err(LoginError::host("revision conflict"))
        };
        if first {
            self.0.done.notify_one();
        }
        result
    }
}

fn grant(refresh: &str) -> Value {
    json!({"access_token":"access","id_token":"id","refresh_token":refresh})
}

async fn setup(identity: Option<&str>, hold: bool) -> Test<(Store, CodexLogin, TcpListener)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let record = match identity {
        None => None,
        Some(login) => Some(LoginRecord {
            revision: "initial".into(),
            value: serde_json::from_value(json!({"tokens":grant("fake-old"),"loginId":login}))?,
        }),
    };
    let store = Store(Arc::new(Writes {
        hold,
        state: Mutex::new(State {
            record,
            signals: vec![],
        }),
        entered: Notify::new(),
        release: Notify::new(),
        done: Notify::new(),
    }));
    let client = CodexLogin::with_store(store.clone())
        .issuer(&format!("http://{}", listener.local_addr()?))?
        .client_id("offline");
    Ok((store, client, listener))
}

async fn cancel(client: &CodexLogin, listener: &TcpListener) -> Test {
    let mut work = Box::pin(client.refresh());
    let (mut peer, _) = tokio::select! {
        socket=listener.accept()=>socket?,
        _=work.as_mut()=>return Err("refresh ended before POST".into()),
    };
    let mut line = String::new();
    BufReader::new(&mut peer).read_line(&mut line).await?;
    assert_eq!(line, "POST /oauth/token HTTP/1.1\r\n");
    drop(work);
    let body = grant("fake-next").to_string();
    let head = format!(
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    peer.write_all(head.as_bytes()).await?;
    peer.write_all(body.as_bytes()).await?;
    Ok(())
}

async fn rotation(hold: bool) -> Test<Value> {
    let (store, client, listener) = setup(Some(if hold { "busy" } else { "tick" }), hold).await?;
    cancel(&client, &listener).await?;
    store.0.entered.notified().await;
    let next = if hold {
        let trace = Trace::default();
        let (next, served) = tokio::join!(client.refresh(), trace.serve(listener, vec![(200, grant("winner"))]));
        served?;
        assert_eq!(trace.take().len(), 1);
        store.0.release.notify_one();
        next?.refresh_token
    } else {
        "not requested".to_owned()
    };
    store.0.done.notified().await;
    let state = store.0.state.lock().await;
    let saved = state
        .record
        .as_ref()
        .and_then(|record| record.value.tokens.value())
        .ok_or("no write")?;
    Ok(json!({"signals":state.signals,"next":next,"saved":saved.refresh_token}))
}

#[tokio::test]
async fn cancelled_refresh_leaves_the_write_running_without_blocking_the_queue() -> Test {
    let expected: Value = serde_json::from_str(include_str!("late_grant.json"))?;
    let tick = timeout(Duration::from_secs(5), rotation(false)).await??;
    let busy = timeout(Duration::from_secs(5), rotation(true)).await??;
    assert_eq!(json!([tick, busy]), expected);
    Ok(())
}

async fn browser() -> Test {
    let (store, client, listener) = setup(None, true).await?;
    let auth = client.browser(BrowserOptions::default())?;
    let query = format!("code=fixture&state={}", auth.state());
    let trace = Trace::default();
    let mut work = Box::pin(client.complete(&auth, &query));
    let wait = async {
        trace.serve(listener, vec![(200, grant("enrolled"))]).await?;
        store.0.entered.notified().await;
        Ok::<_, std::io::Error>(())
    };
    tokio::select! {
        served=wait=>served?,
        result=work.as_mut()=>{result?;return Err("sign-in returned before commit".into());}
    }
    drop(work);
    assert_eq!(trace.take().len(), 1);
    store.0.release.notify_one();
    store.0.done.notified().await;
    assert_eq!(client.stored_tokens().await?.refresh_token, "enrolled");
    Ok(())
}

#[tokio::test]
async fn leaving_during_the_enrollment_write_still_saves_the_grant() -> Test {
    timeout(Duration::from_secs(5), browser()).await?
}
