//! Exercise the token exchange with a synthetic login and a loopback issuer.
mod login_home;
mod oauth_peer;
use ai_agent_sdk::login::{CopilotFile, CopilotTokens, GitHubGrant, LoginError, LoginFile};
use oauth_peer::Trace;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Fixture {
    github: GitHubGrant,
    cases: Vec<Case>,
    shared: Value,
}
#[derive(Deserialize)]
struct Case {
    url: Option<String>,
    sends: Vec<Value>,
    result: Value,
    status: u16,
    body: Value,
}

fn normalize(mut request: Value) -> Value {
    if let Some(fields) = request.as_object_mut() {
        assert_eq!(fields.remove("body"), Some(json!("")));
        if let Some(path) = fields.remove("path").and_then(|path| path.as_str().map(str::to_owned)) {
            fields.insert("url".into(), json!(format!("https://api.github.com{path}")));
        }
    }
    request
}

fn failure(error: LoginError) -> Value {
    let mut value = json!({"code":error.code,"message":error.message});
    if let Some(kind) = error.kind
        && let Some(fields) = value.as_object_mut()
    {
        fields.insert("kind".into(), json!(kind));
    }
    value
}

async fn check(file: &LoginFile<CopilotFile>, case: Case) -> Result<()> {
    let exchange = CopilotTokens::new(LoginFile::at(file.path()));
    if let Some(url) = case.url {
        let error = exchange.api_root(&url).err().ok_or("unsafe issuer accepted")?;
        assert_eq!(failure(error), case.result);
        assert!(case.sends.is_empty());
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let exchange = exchange.api_root(&format!("http://{}", listener.local_addr()?))?;
    let trace = Trace::default();
    let (response, peer) = tokio::join!(
        exchange.acquire(),
        trace.serve(listener, vec![(case.status, case.body)])
    );
    peer?;
    let requests = trace.take().into_iter().map(normalize).collect::<Vec<_>>();
    assert_eq!(requests, case.sends);
    let value = response.map_or_else(failure, |api| json!(api));
    assert_eq!(value, case.result);
    Ok(())
}

async fn share(file: &LoginFile<CopilotFile>, mut response: Value, expected: Value) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cache =
        CopilotTokens::new(LoginFile::at(file.path())).api_root(&format!("http://{}", listener.local_addr()?))?;
    let mut replies = Vec::new();
    for token in ["api-1", "api-2"] {
        *response.get_mut("token").ok_or("missing fake token")? = json!(token);
        replies.push((200, response.clone()));
    }
    let trace = Trace::default();
    let run = async {
        let (left, right) = tokio::join!(cache.acquire(), cache.acquire());
        let both = [left?, right?];
        let cached = cache.acquire().await?;
        let forced = cache.force_refresh().await?;
        Ok::<_, LoginError>((both, cached, forced))
    };
    let (result, sends) = tokio::join!(run, trace.serve(listener, replies));
    sends?;
    let (both, cached, forced) = result?;
    let calls = trace
        .take()
        .into_iter()
        .map(|request| request.pointer("/headers/authorization").cloned())
        .collect::<Vec<_>>();
    assert_eq!(
        json!({"both":both,"cached":cached,"forced":forced,"calls":calls}),
        expected
    );
    Ok(())
}

#[tokio::test]
async fn exchange_and_cache_match_typescript() -> Result<()> {
    let home = login_home::Home::create()?;
    let fixture: Fixture = serde_json::from_str(include_str!("copilot_tokens.json"))?;
    let store = LoginFile::at(home.0.join("auth.json"));
    let grant = CopilotFile {
        version: 1,
        github: fixture.github,
        client_id: None,
        obtained_at: None,
        extra: Default::default(),
    };
    let revision = store.commit(&grant, None).await?;
    assert_eq!(fixture.cases.len(), 7);
    let grant = fixture.cases.first().ok_or("missing response")?.body.clone();
    for case in fixture.cases {
        timeout(Duration::from_secs(10), check(&store, case)).await??;
    }
    timeout(Duration::from_secs(10), share(&store, grant, fixture.shared)).await??;
    assert_eq!(store.revision().await?, Some(revision));
    Ok(())
}
