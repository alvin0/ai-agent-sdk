//! Device login compared with the TypeScript client and a deterministic timer.
mod login_home;
mod oauth_peer;
use ai_agent_sdk::login::{CopilotFile, CopilotLogin, CopilotProgress, CopilotTimer, LoginFile};
use oauth_peer::Trace;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    time::{Duration, SystemTime},
};
use tokio::{net::TcpListener, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Scenario {
    replies: Vec<Value>,
    trace: Vec<Value>,
    value: Option<Value>,
    result: Value,
}

#[derive(Default)]
struct Timer(Cell<Duration>);

impl CopilotTimer for Timer {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + self.0.get()
    }
    async fn sleep(&self, delay: Duration) {
        self.0.set(self.0.get() + delay)
    }
}

fn progress(trace: &Trace, event: CopilotProgress<'_>) {
    match event {
        CopilotProgress::Prompt(code) => trace.push(json!({"prompt":{
            "verificationUrl":code.verification_url,"userCode":code.user_code,"deviceCode":code.device_code,
            "intervalSeconds":code.interval.as_secs(),"expiresInSeconds":code.expires_in.as_secs(),
        }})),
        CopilotProgress::Poll { elapsed, interval } => trace.push(json!({
            "elapsed":elapsed.as_millis(),"interval":interval.as_secs()
        })),
    }
}

fn to_fixture(mut event: Value) -> Value {
    if let Some(fields) = event.as_object_mut()
        && let Some(path) = fields.remove("path").and_then(|s| s.as_str().map(str::to_owned))
    {
        fields.insert("url".into(), json!(format!("https://github.com{path}")));
    }
    event
}

async fn scenario(case: Scenario) -> Test {
    let home = login_home::Home::create()?;
    let path = home.0.join("login.json");
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}", listener.local_addr()?);
    let login = CopilotLogin::new(LoginFile::at(&path))
        .client_id("fixture-client")
        .issuer(&issuer)?;
    let trace = Trace::default();
    let timer = Timer::default();
    let replies = case.replies.into_iter().map(|body| (200, body)).collect();
    let (result, peer) = tokio::join!(
        login.device_with_timer(&timer, |event| progress(&trace, event)),
        trace.serve(listener, replies)
    );
    peer?;
    let events = trace.take().into_iter().map(to_fixture).collect::<Vec<_>>();
    assert_eq!(events, case.trace);
    let actual = match result {
        Ok(grant) => json!({"scope":grant.github.scope}),
        Err(error) => json!({"code":error.code,"message":error.message,"reason":error.reason}),
    };
    assert_eq!(actual, case.result);
    let file = LoginFile::<CopilotFile>::at(path).read().await?;
    assert_eq!(file.map(|record| json!(record.value)), case.value);
    Ok(())
}

#[tokio::test]
async fn device_authorization_matches_typescript() -> Test {
    let cases: Vec<Scenario> = serde_json::from_str(include_str!("copilot_login.json"))?;
    assert_eq!(cases.len(), 6);
    for case in cases {
        timeout(Duration::from_secs(10), scenario(case)).await??;
    }
    Ok(())
}
