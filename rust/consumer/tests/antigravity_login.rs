//! One-use browser login, project lookup and renewal against local services.
mod login_home;
mod oauth_peer;
use ai_agent_sdk::login::{AntigravityFile, AntigravityLogin, AntigravityOptions, LoginError, LoginFile};
use oauth_peer::Trace;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    time::{Duration, timeout},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn normalize_url(url: &str, root: &str) -> Result<String> {
    let url = url.replace(root, "https://fixture.invalid");
    let mut result = url.clone();
    for key in ["state=", "code_challenge="] {
        let (_, rest) = url.split_once(key).ok_or("missing PKCE parameter")?;
        let (random, _) = rest.split_once('&').ok_or("expected PKCE parameter")?;
        assert_eq!(random.len(), 43);
        result = result.replace(random, "%3Crandom%3E");
    }
    Ok(result)
}

fn redact(sends: &mut [Value]) -> Result<()> {
    let form = sends
        .first_mut()
        .and_then(|request| request.get_mut("body"))
        .ok_or("no exchange")?;
    let body = form.as_str().ok_or("expected form")?;
    let (prefix, verifier) = body.split_once("code_verifier=").ok_or("missing verifier")?;
    assert_eq!(verifier.len(), 43);
    *form = json!(format!("{prefix}code_verifier=<verifier>"));
    Ok(())
}

fn error<T>(result: std::result::Result<T, LoginError>) -> Result<Value> {
    let error = result.err().ok_or("expected callback rejection")?;
    Ok(json!({"code":error.code,"message":error.message}))
}

fn tokens(file: &AntigravityFile) -> Value {
    json!([file.tokens.access_token, file.tokens.refresh_token])
}

async fn run(app: &AntigravityLogin, storage: &LoginFile<AntigravityFile>, root: &str) -> Result<Value> {
    let auth = app.authorize("http://localhost:51121/oauth-callback")?;
    let url = normalize_url(auth.url(), root)?;
    let query = format!("code=fixture-code&state={}", auth.state());
    let mismatch = error(app.complete(&auth, "code=fixture-code&state=incorrect").await)?;
    assert!(storage.read().await?.is_none());
    let result = app.complete(&auth, &query).await?;
    let replay = error(app.complete(&auth, &query).await)?;
    let record = storage.read().await?.ok_or("missing login")?;
    let mut file = record.value;
    assert_eq!(file.login_id.as_ref().map(String::len), Some(36));
    assert!(file.obtained_at.ends_with('Z'));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    assert!(u128::from(file.tokens.expires_at) > now.as_millis());
    let fields = json!({"version":file.version,"projectId":file.project_id,
        "clientId":file.client_id,"account":file.extra.get("account")});
    let credentials = tokens(&app.credentials().await?);
    file.tokens.expires_at = 0;
    storage.commit(&file, Some(&record.revision)).await?;
    let (left, right) = tokio::join!(app.credentials(), app.credentials());
    let refreshed = [tokens(&left?), tokens(&right?)];
    assert_eq!(
        tokens(&storage.read().await?.ok_or("missing renewal")?.value),
        refreshed.first().ok_or("missing")?.clone()
    );
    Ok(json!({"url":url,"mismatch":mismatch,"result":result,"replay":replay,
        "fields":fields,"credentials":credentials,"refreshed":refreshed}))
}

async fn scenario(extensions: bool) -> Result<()> {
    let mut reference: Value = serde_json::from_str(include_str!("antigravity_login.json"))?;
    let expected = reference.get_mut("sends").ok_or("missing trace")?.take();
    let replies = reference.get_mut("replies").ok_or("missing responses")?.take();
    let home = login_home::Home::create()?;
    let file = LoginFile::at(home.0.join("login.json"));
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let root = format!("http://{}", server.local_addr()?);
    let settings = AntigravityOptions {
        client_id: Some("offline".into()),
        client_secret: Some("fixture".into()),
        authorization_url: Some(format!("{root}/consent")),
        token_url: Some(format!("{root}/token")),
        user_info_url: Some(format!("{root}/account")),
        base_url: Some(root.clone()),
        allow_insecure_http: true,
        ..AntigravityOptions::default()
    };
    let app = AntigravityLogin::new(LoginFile::at(file.path()), settings);
    let trace = Trace::default();
    let replies = replies
        .as_array()
        .ok_or("expected replies")?
        .iter()
        .cloned()
        .map(|mut row| {
            if extensions && let Some(fields) = row.as_object_mut() {
                fields.insert(
                    "unused".into(),
                    (0..200).fold(Value::Null, |inner, _| Value::Array(vec![inner])),
                );
            }
            (200, row)
        })
        .collect();
    let peer = async {
        trace.serve(server, replies).await?;
        Result::Ok(())
    };
    let (actual, ()) = tokio::try_join!(run(&app, &file, &root), peer)?;
    let fields = reference.as_object_mut().ok_or("missing reference")?;
    fields.remove("sends");
    fields.remove("replies");
    let mut sends = trace.take();
    redact(&mut sends)?;
    assert_eq!(json!(sends), expected);
    assert_eq!(actual, reference);
    Ok(())
}

#[tokio::test]
async fn login_and_renewal_match_typescript() -> Result<()> {
    timeout(Duration::from_secs(12), scenario(false)).await?
}

#[test]
fn invalid_browser_settings_match_typescript() -> Result<()> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("antigravity_settings.json"))?;
    assert_eq!(cases.len(), 6);
    let home = login_home::Home::create()?;
    for case in cases {
        let field = |key: &str| case.pointer(key).and_then(Value::as_str).ok_or("missing setting");
        let options = AntigravityOptions {
            client_id: Some(field("/settings/clientId")?.into()),
            authorization_url: Some(field("/settings/authorizationUrl")?.into()),
            ..Default::default()
        };
        let file = LoginFile::at(home.0.join("unused.json"));
        let app = AntigravityLogin::new(file, options);
        let error = app
            .authorize(field("/settings/redirectUri")?)
            .err()
            .ok_or("expected refusal")?;
        assert_eq!(
            error.code,
            case.get("code").and_then(Value::as_str).unwrap_or("INVALID_REQUEST")
        );
        assert_eq!(error.message, field("/message")?);
    }
    Ok(())
}

#[tokio::test]
async fn extensions_on_token_project_account_and_renewal_keep_the_login() -> Result<()> {
    timeout(Duration::from_secs(10), scenario(true)).await?
}
