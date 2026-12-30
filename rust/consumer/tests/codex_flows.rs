//! Browser and device sign-in over loopback. All identities are invented.
mod login_home;
mod oauth_peer;
use ai_agent_sdk::login::{BrowserOptions, CodexFile, CodexLogin, DeviceProgress, LoginFile};
use oauth_peer::Trace;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    time::{Duration, timeout},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value.get(key).ok_or_else(|| format!("missing {key}").into())
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    field(value, key)?
        .as_str()
        .ok_or_else(|| format!("invalid {key}").into())
}

struct Setup {
    _home: login_home::Home,
    file: LoginFile<CodexFile>,
    login: CodexLogin,
    issuer: String,
    fixture: Value,
}

async fn setup() -> Result<(Setup, TcpListener)> {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}", server.local_addr()?);
    let home = login_home::Home::create()?;
    let path = home.0.join("auth.json");
    let login = CodexLogin::new(LoginFile::at(&path))
        .issuer(&issuer)?
        .client_id("offline");
    let file = LoginFile::at(path);
    let fixture = serde_json::from_str(include_str!("codex_flows.json"))?;
    Ok((
        Setup {
            _home: home,
            file,
            login,
            issuer,
            fixture,
        },
        server,
    ))
}

impl Setup {
    async fn tokens(&self) -> Result<Value> {
        let entry = self.file.read().await?.ok_or("missing login")?;
        assert_eq!(entry.value.auth_mode.as_deref(), Some("chatgpt"));
        assert_eq!(entry.value.login_id.as_ref().map(String::len), Some(36));
        assert!(entry.value.last_refresh.value().is_some_and(|time| time.ends_with('Z')));
        Ok(serde_json::to_value(
            entry.value.tokens.value().ok_or("missing tokens")?,
        )?)
    }

    fn expected(&self, name: &str) -> Result<Vec<Value>> {
        let rows = field(&self.fixture, name)?
            .to_string()
            .replace("https://offline.invalid", &self.issuer)
            .replace(
                "https%3A%2F%2Foffline.invalid",
                &self.issuer.replace(':', "%3A").replace('/', "%2F"),
            );
        Ok(serde_json::from_str(&rows)?)
    }
}

async fn device() -> Result<()> {
    let (app, listener) = setup().await?;
    let replies = ["deviceCode", "deviceGrant", "tokens"]
        .into_iter()
        .map(|key| Ok((200, field(&app.fixture, key)?.clone())))
        .collect::<Result<Vec<_>>>()?;
    let trace = Trace::default();
    let actions = async {
        let tokens = app
            .login
            .device(|event| match event {
                DeviceProgress::Prompt(code) => trace.push(json!({"prompt":{
                    "verificationUrl":code.verification_url,"userCode":code.user_code,
                    "deviceAuthId":code.device_auth_id,"intervalSeconds":code.interval().as_secs()
                }})),
                DeviceProgress::Poll(_) => trace.push(json!("poll")),
            })
            .await?;
        assert_eq!(app.tokens().await?, serde_json::to_value(&tokens)?);
        trace.push(serde_json::to_value(tokens)?);
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let (login, server) = tokio::join!(actions, trace.serve(listener, replies));
    login?;
    server?;
    let expected = app.expected("device")?;
    assert_eq!(trace.take(), expected.get(..6).ok_or("missing device exchange")?);
    Ok(())
}

#[tokio::test]
async fn device_login_matches_typescript() -> Result<()> {
    timeout(Duration::from_secs(10), device()).await?
}

async fn browser() -> Result<()> {
    let (app, listener) = setup().await?;
    let replies = vec![(200, field(&app.fixture, "tokens")?.clone())];
    let auth = app.login.browser(BrowserOptions {
        workspace_id: Some("fixture-workspace".into()),
        ..BrowserOptions::default()
    })?;
    let (before, challenge) = auth.url().split_once("code_challenge=").ok_or("missing challenge")?;
    let (challenge, after) = challenge.split_once('&').ok_or("missing method")?;
    assert_eq!(challenge.len(), 43);
    assert_eq!(auth.state().len(), 43);
    let url = format!("{before}code_challenge=%7Bchallenge%7D&{after}").replace(auth.state(), "%7Bstate%7D");
    let failure = app
        .login
        .complete(&auth, "code=fixture&state=wrong")
        .await
        .err()
        .ok_or("missing state mismatch")?;
    assert!(app.file.read().await?.is_none());
    let query = format!("code=fixture&state={}", auth.state());
    let trace = Trace::default();
    let (result, server) = tokio::join!(app.login.complete(&auth, &query), trace.serve(listener, replies));
    let tokens = result?;
    server?;
    assert_eq!(serde_json::to_value(&tokens)?, app.tokens().await?);
    let mut calls = trace.take();
    assert_eq!(calls.len(), 1);
    let mut request = calls.pop().ok_or("no exchange")?;
    let (body, verifier) = text(&request, "body")?
        .split_once("code_verifier=")
        .ok_or("missing verifier")?;
    let length = verifier.len();
    let sanitized = format!("{body}code_verifier={{verifier}}");
    *request.get_mut("body").ok_or("missing body")? = json!(sanitized);
    let actual = vec![
        json!({"url":url,"state":auth.state().len(),"verifier":length}),
        json!({"code":failure.code,"message":failure.message}),
        request,
        json!(tokens),
    ];
    assert_eq!(actual, app.expected("browser")?);
    Ok(())
}

#[tokio::test]
async fn browser_login_matches_typescript() -> Result<()> {
    timeout(Duration::from_secs(10), browser()).await?
}
