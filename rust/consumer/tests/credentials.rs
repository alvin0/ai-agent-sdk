//! A source can block, fail, or be cancelled while other callers are queued.
use ai_agent_sdk::{
    Error,
    runtime::{AccessToken, CredentialSource, Credentials},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::sync::Notify;

type Test = Result<(), Box<dyn std::error::Error>>;

struct Source {
    mode: Mode,
    calls: Arc<AtomicUsize>,
    started: Arc<Notify>,
}

enum Mode {
    Wait(Arc<Notify>),
    Fail,
    Expired,
}

impl CredentialSource for Source {
    async fn refresh(&self) -> Result<AccessToken, Error> {
        let first = self.calls.fetch_add(1, Ordering::SeqCst) == 0;
        tokio::task::yield_now().await;
        if first {
            match &self.mode {
                Mode::Wait(release) => {
                    self.started.notify_one();
                    release.notified().await
                }
                Mode::Fail => return Err(Error::host("store unavailable")),
                Mode::Expired => return Ok(AccessToken::new("expired", SystemTime::UNIX_EPOCH)),
            }
        }
        Ok(AccessToken::new("fresh", SystemTime::now() + Duration::from_secs(3600)))
    }
}

fn setup(mode: Mode) -> (Arc<Credentials<Source>>, Arc<AtomicUsize>, Arc<Notify>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(Notify::new());
    let source = Source {
        mode,
        calls: Arc::clone(&calls),
        started: Arc::clone(&started),
    };
    (Credentials::new(source, Duration::from_secs(60)), calls, started)
}

#[tokio::test]
async fn joined_callers_receive_the_same_failure_then_retry_together() -> Test {
    let (cache, calls, _) = setup(Mode::Fail);
    let (left, right) = tokio::join!(cache.resolve(), cache.resolve());
    assert_eq!(left, Err(Error::host("store unavailable")));
    assert_eq!(right, left);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let (left, right) = tokio::join!(cache.resolve(), cache.resolve());
    assert_eq!(left?, "fresh");
    assert_eq!(right?, "fresh");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn cancelled_waiter_and_invalidation_preserve_the_shared_exchange() -> Test {
    let release = Arc::new(Notify::new());
    let (cache, calls, started) = setup(Mode::Wait(release.clone()));
    let owner = Arc::clone(&cache);
    let leader = tokio::spawn(async move { owner.resolve().await });
    started.notified().await;
    let cancel = async {
        tokio::task::yield_now().await;
        leader.abort();
        cache.invalidate();
        release.notify_one();
    };
    let (result, ()) = tokio::join!(tokio::time::timeout(Duration::from_secs(5), cache.resolve()), cancel);
    assert_eq!(result??, "fresh");
    assert_eq!(cache.resolve().await?, "fresh");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    cache.invalidate();
    assert_eq!(cache.resolve().await?, "fresh");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn never_cache_or_serve_an_expired_token() -> Test {
    let (cache, calls, _) = setup(Mode::Expired);
    assert_eq!(
        cache.resolve().await,
        Err(Error::host("Credential source returned an expired token"))
    );
    assert_eq!(cache.resolve().await?, "fresh");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

mod provider_peer;
use ai_agent_sdk::{
    Agent, Runtime,
    runtime::http::{HttpModel, Retry},
};
use tokio::net::TcpListener;

#[derive(serde::Deserialize)]
struct Fixture {
    data: String,
    trace: Vec<String>,
}

#[derive(Default, Clone)]
struct Trace(Arc<std::sync::Mutex<Vec<String>>>);

impl Trace {
    fn log(&self, message: impl Into<String>) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(message.into());
    }
}

struct Refresh(Trace, AtomicUsize);

impl CredentialSource for Refresh {
    async fn refresh(&self) -> Result<AccessToken, Error> {
        self.0.log("refresh");
        let index = self.1.fetch_add(1, Ordering::SeqCst) + 1;
        let ttl = if index == 1 { 30 } else { 3600 };
        Ok(AccessToken::new(
            format!("local-{index}"),
            SystemTime::now() + Duration::from_secs(ttl),
        ))
    }
}

async fn serve(server: TcpListener, trace: Trace, data: String) -> std::io::Result<()> {
    for status in [503, 200, 200, 401, 200] {
        let (mut socket, _) = server.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        assert_eq!(request.path, "/responses");
        assert_eq!(request.body.get("model").and_then(|v| v.as_str()), Some("gpt-6-luna"));
        assert!(!request.body.to_string().contains("local-"));
        let auth = request
            .headers
            .get("authorization")
            .ok_or_else(|| std::io::Error::other("missing bearer"))?;
        trace.log(format!("{status} {auth}"));
        provider_peer::reply(socket, status, if status == 200 { &data } else { "{}" }).await?;
    }
    Ok(())
}

async fn round_trip() -> Test {
    let fixture: Fixture = serde_json::from_str(include_str!("credentials.json"))?;
    let trace = Trace::default();
    let source = Credentials::new(Refresh(trace.clone(), AtomicUsize::default()), Duration::from_secs(60));
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let endpoint = format!("http://{}/responses", server.local_addr()?);
    let peer = tokio::spawn(serve(server, trace.clone(), fixture.data));
    let resolved = trace.clone();
    let provider = HttpModel::new(&endpoint, move || {
        resolved.log("resolve");
        let cache = source.clone();
        async move { cache.resolve().await }
    })?
    .with_retry(Retry {
        max_retries: 1,
        initial_delay_ms: 1,
        max_delay_ms: 1,
        codes: vec!["SERVER".into()],
    });
    let runtime = Runtime::builder().model_provider("openai", provider).build()?;
    let agent = Agent::builder("agent").model("openai", "gpt-6-luna").build()?;
    for _ in 0..4 {
        match runtime.session(&agent).open()?.run("hello").await {
            Ok(answer) => {
                assert_eq!(answer.report.model_calls, 1);
                trace.log(answer.text);
                trace.log(answer.usage.total_tokens.ok_or("missing usage")?.to_string());
            }
            Err(Error::Model { code, status, .. }) => {
                trace.log(code);
                trace.log(status.ok_or("missing HTTP status")?.to_string());
            }
            Err(error) => return Err(error.into()),
        }
    }
    runtime.close(Duration::from_secs(1)).await;
    peer.await??;
    assert_eq!(*trace.0.lock().map_err(|_| "trace unavailable")?, fixture.trace);
    Ok(())
}

#[tokio::test]
async fn refresh_and_replay_match_typescript() -> Test {
    tokio::time::timeout(Duration::from_secs(10), round_trip()).await?
}
