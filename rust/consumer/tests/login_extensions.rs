//! Login replies from offline peers include extension data outside the SDK's schema.
mod login_home;
mod oauth_peer;

use ai_agent_sdk::login::{CodexLogin, CopilotLogin, CopilotTimer, CopilotTokens, LoginFile};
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
struct Case {
    codex: Codex,
    copilot: Copilot,
}

#[derive(Deserialize)]
struct Refresh {
    status: u16,
    text: String,
    result: Value,
}

#[derive(Deserialize)]
struct Codex {
    rows: Vec<String>,
    claims: Value,
    refresh: Vec<Refresh>,
    access: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Copilot {
    rows: Vec<String>,
    token: Value,
    scope: String,
    login: String,
    account_id: u64,
}

#[derive(Default)]
struct Timer(Cell<Duration>);

impl CopilotTimer for Timer {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + self.0.get()
    }

    async fn sleep(&self, delay: Duration) {
        self.0.set(self.0.get() + delay);
    }
}

async fn serve(server: TcpListener, rows: Vec<String>) -> Test {
    let trace = Trace::default();
    let count = rows.len();
    trace
        .serve(server, rows.into_iter().map(|body| (200, body)).collect())
        .await?;
    assert_eq!(trace.take().len(), count);
    Ok(())
}

async fn codex(case: Codex) -> Test {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let home = login_home::Home::create()?;
    let login = CodexLogin::new(LoginFile::at(home.0.join("auth.json")))
        .issuer(&format!("http://{}", listener.local_addr()?))?
        .client_id("fixture-client");
    let mut replies = case.rows.into_iter().map(|body| (200, body)).collect::<Vec<_>>();
    for item in &case.refresh {
        replies.push((item.status, item.text.clone()));
    }
    let trace = Trace::default();
    let run = async {
        let tokens = login.device(|_| {}).await?;
        assert_eq!(tokens.access_token, case.access);
        assert_eq!(login.stored_tokens().await?.access_token, case.access);
        let headers = tokens.generation_headers(None, "fixture")?;
        let header = |name: &str| {
            headers
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(
            header("chatgpt-account-id"),
            case.claims.get("accountId").and_then(Value::as_str)
        );
        assert_eq!(header("x-openai-fedramp"), Some("true"));
        for item in case.refresh {
            let actual = match login.refresh().await {
                Ok(rotated) => json!(rotated.access_token),
                Err(error) => json!([error.code, error.message]),
            };
            assert_eq!(actual, item.result);
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let peer = async {
        trace.serve(listener, replies).await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    tokio::try_join!(run, peer)?;
    Ok(())
}

async fn copilot(case: Copilot) -> Test {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}", listener.local_addr()?);
    let home = login_home::Home::create()?;
    let path = home.0.join("login.json");
    let login = CopilotLogin::new(LoginFile::at(&path))
        .client_id("fixture-client")
        .issuer(&issuer)?;
    let run = async {
        let grant = login.device_with_timer(&Timer::default(), |_| {}).await?;
        assert_eq!(grant.github.scope.as_deref(), Some(case.scope.as_str()));
        let account = grant.extra.get("account").ok_or("missing account")?;
        assert_eq!(account.get("login"), Some(&json!(case.login)));
        assert_eq!(account.get("id"), Some(&json!(case.account_id)));
        let service = CopilotTokens::new(LoginFile::at(&path)).api_root(&issuer)?;
        assert_eq!(json!(service.acquire().await?), case.token);
        service.invalidate();
        Ok(())
    };
    tokio::try_join!(run, serve(listener, case.rows))?;
    Ok(())
}

fn cases() -> Result<Vec<Case>, serde_json::Error> {
    serde_json::from_str(include_str!("login_extensions.json"))
}

#[tokio::test]
async fn codex_uses_account_and_routing_claims_with_unrelated_fields() -> Test {
    for case in cases()? {
        timeout(Duration::from_secs(10), codex(case.codex)).await??;
    }
    Ok(())
}

#[tokio::test]
async fn copilot_reads_device_account_and_exchange_fields_only() -> Test {
    for case in cases()? {
        timeout(Duration::from_secs(10), copilot(case.copilot)).await??;
    }
    Ok(())
}
