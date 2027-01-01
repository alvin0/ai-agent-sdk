//! Token refresh from two independent stores, with real revision conflicts.
mod login_home;
mod oauth_peer;
use ai_agent_sdk::login::{CodexFile, CodexLogin, CodexTokens, LoginError, LoginFile};
use oauth_peer::Trace;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    time::{Duration, timeout},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    initial: CodexFile,
    legacy: Value,
    automatic: Value,
    failures: Vec<Failure>,
    results: Vec<Value>,
    winners: Vec<Winner>,
}

#[derive(Deserialize)]
struct Failure {
    status: u16,
    body: Value,
}

#[derive(Deserialize)]
struct Winner {
    value: CodexFile,
    status: u16,
    result: Value,
}

async fn login(dir: &login_home::Home) -> Result<(CodexLogin, TcpListener, LoginFile<CodexFile>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let file = LoginFile::<CodexFile>::at(dir.0.join("login.json"));
    let login = CodexLogin::new(LoginFile::at(file.path()))
        .issuer(&url)?
        .client_id("offline");
    Ok((login, listener, file))
}

fn outcome(result: std::result::Result<CodexTokens, LoginError>) -> Value {
    match result {
        Ok(tokens) => json!(tokens),
        Err(error) => json!({"code":error.code,"message":error.message}),
    }
}

async fn automatic() -> Result<()> {
    let case: Case = serde_json::from_str(include_str!("codex_refresh.json"))?;
    let home = login_home::Home::create()?;
    let (client, listener, file) = login(&home).await?;
    file.commit(&case.initial, None).await?;
    let trace = Trace::default();
    let responses = vec![
        (200, json!({"access_token":"rotated-1"})),
        (200, json!({"access_token":"rotated-2"})),
    ];
    let run = async {
        let (first, second) = tokio::join!(client.tokens(), client.tokens());
        let both = [first?, second?];
        let result = client.tokens().await?;
        let forced = client.refresh().await?;
        Ok::<_, LoginError>((both, result, forced))
    };
    let (credentials, server) = tokio::join!(run, trace.serve(listener, responses));
    let (both, result, forced) = credentials?;
    server?;
    let mut sends = Vec::new();
    for request in trace.take() {
        assert_eq!(request.get("path"), Some(&json!("/oauth/token")));
        assert_eq!(
            request.get("headers"),
            Some(&json!({"content-type":"application/json"}))
        );
        assert_eq!(request.get("method"), Some(&json!("POST")));
        sends.push(request.get("body").ok_or("no body")?.clone());
    }
    assert_eq!(
        json!({"sends":sends,"both":both,"result":result,"forced":forced}),
        case.automatic
    );
    Ok(())
}

#[tokio::test]
async fn automatic_and_forced_refresh_match_typescript() -> Result<()> {
    timeout(Duration::from_secs(10), automatic()).await?
}

#[tokio::test]
async fn invalid_and_refused_grants_preserve_the_login() -> Result<()> {
    let case: Case = serde_json::from_str(include_str!("codex_refresh.json"))?;
    let home = login_home::Home::create()?;
    let (client, listener, file) = login(&home).await?;
    let revision = file.commit(&case.initial, None).await?;
    let trace = Trace::default();
    let count = case.failures.len();
    let responses = case
        .failures
        .into_iter()
        .map(|failure| (failure.status, failure.body))
        .collect();
    let run = async {
        let mut errors = Vec::new();
        for _ in 0..count {
            errors.push(outcome(client.refresh().await));
            assert_eq!(file.revision().await?.as_ref(), Some(&revision));
        }
        Ok::<_, LoginError>(errors)
    };
    let (errors, server) = timeout(Duration::from_secs(10), async {
        tokio::join!(run, trace.serve(listener, responses))
    })
    .await?;
    server?;
    assert_eq!(errors?, case.results);
    assert_eq!(trace.take().len(), count);
    Ok(())
}

async fn compete(initial: &CodexFile, other: Winner) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let home = login_home::Home::create()?;
    let (client, listener, file) = login(&home).await?;
    let revision = file.commit(initial, None).await?;
    let writer = async {
        let (mut peer, _) = listener.accept().await?;
        let mut reader = BufReader::new(&mut peer);
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        assert_eq!(line, "POST /oauth/token HTTP/1.1\r\n");
        let next = file.commit(&other.value, Some(&revision)).await?;
        let data = json!({"access_token":"stale"}).to_string();
        let status = other.status;
        let head = format!(
            "HTTP/1.1 {status} Fixture\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            data.len()
        );
        peer.write_all(head.as_bytes()).await?;
        peer.write_all(data.as_bytes()).await?;
        Ok::<_, Box<dyn std::error::Error>>(next)
    };
    let (result, winner) = tokio::join!(client.refresh(), writer);
    assert_eq!(file.revision().await?, Some(winner?));
    assert_eq!(outcome(result), other.result);
    Ok(())
}

#[tokio::test]
async fn only_adopt_a_competing_grant_from_the_same_login() -> Result<()> {
    let case: Case = serde_json::from_str(include_str!("codex_refresh.json"))?;
    assert_eq!(case.winners.len(), 4);
    for winner in case.winners {
        timeout(Duration::from_secs(10), compete(&case.initial, winner)).await??;
    }
    Ok(())
}

#[tokio::test]
async fn legacy_grant_receives_a_portable_login_id() -> Result<()> {
    let case: Case = serde_json::from_str(include_str!("codex_refresh.json"))?;
    let home = login_home::Home::create()?;
    let (client, listener, file) = login(&home).await?;
    let legacy = CodexFile {
        tokens: case.initial.tokens,
        ..CodexFile::default()
    };
    file.commit(&legacy, None).await?;
    let trace = Trace::default();
    let replies = vec![(200, json!({"access_token":"fresh"}))];
    let (result, server) = timeout(Duration::from_secs(10), async {
        tokio::join!(client.refresh(), trace.serve(listener, replies))
    })
    .await?;
    server?;
    let current = file.read().await?.ok_or("missing grant")?.value;
    assert_eq!(
        json!({"loginId":current.login_id,"mode":current.auth_mode,"tokens":result?}),
        case.legacy
    );
    Ok(())
}

#[tokio::test]
async fn abandoning_the_rotation_after_the_response_does_not_spend_the_login() -> Result<()> {
    timeout(Duration::from_secs(5), abandon_rotation()).await?
}

async fn abandon_rotation() -> Result<()> {
    let case: Case = serde_json::from_str(include_str!("codex_refresh.json"))?;
    let observed: Value = serde_json::from_str(include_str!("rotated_grant.json"))?;
    let home = login_home::Home::create()?;
    let (client, listener, file) = login(&home).await?;
    let initial = file.commit(&case.initial, None).await?;
    let before = std::fs::read(file.path())?;
    let trace = Trace::default();
    let grant = json!({"id_token":"fake-id","access_token":"fake-access","refresh_token":"fake-next"});
    // Once the peer answers, drop the waiting application future. No other
    // client may read a spent refresh token or have to issue a second request.

    tokio::select! {
        biased;
        reply = trace.serve(listener, vec![(200, grant)]) => reply?,
        result = client.refresh() => {
            result?;
        }
    }
    // The detached writer atomically replaces this private fixture once. A single
    // open sees the old or new bytes. Opening the store across the rename would
    // correctly fail its check that the handle and path still identify one file.
    while std::fs::read(file.path())? == before {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let saved = file.read().await?.ok_or("missing existing grant")?;
    assert_ne!(saved.revision, initial);
    let actual = serde_json::to_value(saved.value)?;
    assert_eq!(
        actual.pointer("/tokens/refresh_token"),
        observed.pointer("/refresh/saved")
    );
    let current = client.tokens().await?;
    assert_eq!(
        serde_json::to_value(current)?.get("refresh_token"),
        observed.pointer("/refresh/saved")
    );
    assert_eq!(trace.take().len(), 1);
    Ok(())
}
