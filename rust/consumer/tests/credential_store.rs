//! Revision-checked application stores behind the public provider login APIs.
mod oauth_peer;
use ai_agent_sdk::Cancel;
use ai_agent_sdk::login::{
    AntigravityFile, AntigravityLogin, AntigravityMemoryStore, AntigravityOptions, CodexLogin, CopilotTokens,
    CredentialStore, LoginError, LoginRecord,
};
use oauth_peer::Trace;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    time::{Duration, timeout},
};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn extended() -> Test<Vec<(u16, Value)>> {
    let fixture: Value = serde_json::from_str(include_str!("antigravity_login.json"))?;
    let replies = fixture.get("replies").and_then(Value::as_array).ok_or("no replies")?;
    let mut rows = vec![];
    for mut reply in replies.iter().take(3).cloned() {
        let mut unused = Value::Null;
        for _ in 0..200 {
            unused = Value::Array(vec![unused]);
        }
        reply
            .as_object_mut()
            .ok_or("body must be an object")?
            .insert("unused".into(), unused);
        rows.push((200, reply));
    }
    Ok(rows)
}

async fn update(store: &AntigravityMemoryStore, record: &LoginRecord<AntigravityFile>) -> Value {
    match store
        .commit(record.value.clone(), Some(record.revision.clone()), Cancel::new())
        .await
    {
        Ok(revision) => json!(revision),
        Err(err) => json!({"code":err.code,"message":err.message}),
    }
}

async fn google(store: &AntigravityMemoryStore, root: &str) -> Test<Value> {
    let settings = AntigravityOptions {
        client_id: Some("offline".into()),
        client_secret: Some("fixture".into()),
        authorization_url: Some(format!("{root}/consent")),
        token_url: Some(format!("{root}/token")),
        user_info_url: Some(format!("{root}/account")),
        base_url: Some(root.into()),
        allow_insecure_http: true,
        ..Default::default()
    };
    let app = AntigravityLogin::with_store(store.clone(), settings);
    let auth = app.authorize("http://localhost:51121/oauth-callback")?;
    let query = format!("code=fixture-code&state={}", auth.state());
    let identity = app.complete(&auth, &query).await?;
    let current = store.read(Cancel::new()).await?.ok_or("missing login")?;
    let supplied = AntigravityMemoryStore::new(current.value.clone())?;
    let (first, second) = tokio::join!(biased;update(store,&current),update(store,&current));
    let credentials = app.credentials().await?;
    assert_eq!(credentials.tokens.access_token, "first");
    Ok(json!({
        "identity":identity,"writers":[first,second],"initial":current.revision,
        "saved":store.read(Cancel::new()).await?.ok_or("missing commit")?.revision,
        "supplied":supplied.read(Cancel::new()).await?.ok_or("missing supplied file")?.revision
    }))
}

#[tokio::test]
async fn concurrent_writers_and_extended_replies_match_typescript() -> Test {
    let store = AntigravityMemoryStore::default();
    assert!(store.read(Cancel::new()).await?.is_none());
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let root = format!("http://{}", server.local_addr()?);
    let trace = Trace::default();
    let replies = extended()?;
    let mut report = timeout(Duration::from_secs(6), async {
        let serve = async {
            trace.serve(server, replies).await?;
            Test::Ok(())
        };
        tokio::try_join!(google(&store, &root), serve).map(|(data, ())| data)
    })
    .await??;
    report
        .as_object_mut()
        .ok_or("no report")?
        .insert("requests".into(), json!(trace.take().len()));
    let expected: Value = serde_json::from_str(include_str!("credential_store.json"))?;
    assert_eq!(report, expected);
    Ok(())
}

struct Unavailable;

impl<T: ai_agent_sdk::login::LoginDocument> CredentialStore<T> for Unavailable {
    fn id(&self) -> &str {
        "fixture"
    }
    async fn read(&self, _: Cancel) -> Result<Option<LoginRecord<T>>, LoginError> {
        Err(LoginError::host("offline"))
    }
    async fn commit(&self, _: T, _: Option<String>, _: Cancel) -> Result<String, LoginError> {
        Err(LoginError::host("unexpected write"))
    }
}

#[tokio::test]
async fn failed_store_reads_precede_token_use() -> Test {
    let codex = CodexLogin::with_store(Unavailable);
    let copilot = CopilotTokens::with_store(Unavailable);
    assert_eq!(
        codex.stored_tokens().await.err().ok_or("missing failure")?.message,
        "offline"
    );
    assert_eq!(
        copilot.acquire().await.err().ok_or("missing failure")?.message,
        "offline"
    );
    Ok(())
}

#[derive(Default, Clone)]
struct SlowStore {
    started: std::sync::Arc<tokio::sync::Notify>,
    stopped: std::sync::Arc<tokio::sync::Notify>,
}

struct Reading<'a>(&'a tokio::sync::Notify);
impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

impl CredentialStore<AntigravityFile> for SlowStore {
    fn id(&self) -> &str {
        "slow"
    }

    async fn read(&self, _: Cancel) -> Result<Option<LoginRecord<AntigravityFile>>, LoginError> {
        let _waiting = Reading(&self.stopped);
        self.started.notify_one();
        std::future::pending().await
    }

    async fn commit(&self, _: AntigravityFile, _: Option<String>, _: Cancel) -> Result<String, LoginError> {
        Err(LoginError::host("unexpected commit"))
    }
}

#[tokio::test]
async fn dropping_a_resolution_releases_an_unresponsive_store() -> Test {
    let store = SlowStore::default();
    let client = AntigravityLogin::with_store(store.clone(), AntigravityOptions::default());
    let mut work = Box::pin(client.credentials());
    timeout(Duration::from_secs(5), async {
        tokio::select! {
            _=store.started.notified()=>Test::Ok(()),
            result=work.as_mut()=>Err(result.err().ok_or("unexpected credentials")?.into()),
        }
    })
    .await??;
    drop(work);
    timeout(Duration::from_secs(5), store.stopped.notified()).await?;
    Ok(())
}
