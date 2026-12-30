use super::constants::{AUTHORIZATION_URL, SCOPES, TOKEN_URL};
use super::store::Storage;
use super::{array, host_error, http, include, object, raw_text, required, text, uuid};
use crate::io::{AbortSignal, Host, HttpRequest};
use crate::provider_http::policy::Fault;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::form_urlencoded;

pub(crate) const USER_INFO_URL: &str = "https://www.googleapis.com/oauth2/v1/userinfo?alt=json";

fn client_id(options: &Value) -> Result<&str, Fault> {
    if raw_text(options, "clientId").is_none_or(|id| super::trim(id).is_empty()) {
        return Err(Fault::sdk(
            "ANTIGRAVITY_CLIENT_REQUIRED",
            "Antigravity OAuth clientId is required; configure it before signing in",
        ));
    }
    required(options.get("clientId"), "OAuth client")
}

pub(super) fn authorize(host: &impl Host, options: &Value) -> Result<Value, Value> {
    let redirect = http::parse_url(text(options, "redirectUri")).map_err(Fault::task_value)?;
    if redirect.scheme() != "http"
        || !matches!(redirect.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        || !redirect.username().is_empty()
        || redirect.password().is_some()
        || redirect.query().is_some_and(|value| !value.is_empty())
        || redirect.fragment().is_some_and(|value| !value.is_empty())
    {
        return Err(Fault::type_error("Antigravity browser callbacks must use a loopback HTTP URL").task_value());
    }
    let mut bytes = [0; 32];
    host.random_bytes(&mut bytes).map_err(host_error)?;
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    host.random_bytes(&mut bytes).map_err(host_error)?;
    let state = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let client = client_id(options).map_err(Fault::task_value)?;
    let mut url = http::endpoint(
        http::option(options, "authorizationUrl", AUTHORIZATION_URL),
        options.get("allowInsecureHttp") == Some(&Value::Bool(true)),
    )
    .map_err(Fault::task_value)?;
    url.set_query(None);
    let scopes = SCOPES.join(" ");
    url.query_pairs_mut().extend_pairs([
        ("client_id", client),
        ("redirect_uri", redirect.as_str()),
        ("response_type", "code"),
        ("scope", &scopes),
        ("state", &state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]);
    Ok(
        json!({ "url": url.as_str(), "state": state, "verifier": verifier, "redirectUri": redirect.as_str(),
        "clientId": client, "createdAt": host.now_ms() }),
    )
}

pub(super) async fn exchange(
    host: &impl Host,
    signal: &AbortSignal,
    options: &Value,
    fields: &Value,
) -> Result<Value, Value> {
    let started_at = host.now_ms();
    let client = client_id(options).map_err(Fault::task_value)?;
    let mut form = json!({ "client_id": client });
    if let Some(secret) = options.get("clientSecret") {
        if secret.as_str().is_none_or(|secret| super::trim(secret).is_empty()) {
            return Err(
                Fault::type_error("Antigravity OAuth clientSecret must be a non-empty string when supplied")
                    .task_value(),
            );
        }
        include(&mut form, "client_secret", Some(secret));
    }
    if let Some(fields) = fields.as_object() {
        for (key, value) in fields {
            include(&mut form, key, Some(value));
        }
    }
    let encoded = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(
            form.as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| (key.as_str(), value.as_str().unwrap_or_default())),
        )
        .finish();
    let body = http::request_json(
        host,
        signal,
        options,
        HttpRequest {
            url: http::option(options, "tokenUrl", TOKEN_URL).into(),
            method: "POST".into(),
            headers: vec![("content-type".into(), "application/x-www-form-urlencoded".into())],
            body: Some(encoded.into_bytes()),
        },
    )
    .await?;
    let seconds = body
        .get("expires_in")
        .and_then(Value::as_f64)
        .filter(|sec| *sec > 0.0 && *sec <= 31_536_000.0)
        .ok_or_else(|| Fault::sdk("MALFORMED_RESPONSE", "Antigravity token expiry is invalid").task_value())?;
    let access = required(body.get("access_token"), "access token").map_err(Fault::task_value)?;
    let refresh = body
        .get("refresh_token")
        .filter(|value| !value.is_null())
        .or_else(|| fields.get("refresh_token"));
    let refresh = required(refresh, "refresh token").map_err(Fault::task_value)?;
    Ok(json!({ "access_token": access, "refresh_token": refresh, "expires_at": started_at + seconds * 1000.0 }))
}

fn project_id(value: Option<&Value>) -> Option<&str> {
    let value = value?;
    value
        .as_str()
        .or_else(|| raw_text(value, "id"))
        .filter(|id| !super::trim(id).is_empty())
}

fn project_required(message: &str) -> Value {
    Fault::sdk("ANTIGRAVITY_PROJECT_REQUIRED", message).task_value()
}

pub(super) async fn project(
    host: &impl Host,
    signal: &AbortSignal,
    access: &str,
    options: &Value,
) -> Result<Value, Value> {
    let base = http::base_url(options).map_err(Fault::task_value)?;
    let headers = http::headers(access, options);
    let mut metadata = json!({ "metadata": { "ideType": "ANTIGRAVITY" } });
    include(&mut metadata, "cloudaicompanionProject", options.get("projectId"));
    let request = post(format!("{base}/v1internal:loadCodeAssist"), &headers, &metadata);
    let loaded = http::request_json(host, signal, options, request).await?;
    if let Some(project) = project_id(loaded.get("cloudaicompanionProject")) {
        return Ok(json!(project));
    }
    let tiers = array(&loaded, "allowedTiers")
        .iter()
        .map(object)
        .collect::<Result<Vec<_>, _>>()
        .map_err(Fault::task_value)?;
    let tier = tiers
        .into_iter()
        .find(|tier| tier.get("isDefault") == Some(&Value::Bool(true)))
        .and_then(|tier| raw_text(tier, "id"))
        .ok_or_else(|| {
            project_required(
                "This Google account has no Antigravity project; complete setup in Antigravity and sign in again",
            )
        })?;
    let mut body = json!({ "tierId": tier });
    if let Some(metadata) = metadata.as_object() {
        for (key, value) in metadata {
            include(&mut body, key, Some(value));
        }
    }
    let remote = Onboarding { base, headers, options };
    let status = remote.run(host, signal, &body).await?;
    if done(&status)
        && let Some(response) = status.get("response")
    {
        let response = object(response).map_err(Fault::task_value)?;
        if let Some(id) = project_id(response.get("cloudaicompanionProject")) {
            return Ok(json!(id));
        }
    }
    Err(project_required(
        "Antigravity project setup did not complete; finish setup in Antigravity and retry",
    ))
}

struct Onboarding<'a> {
    base: String,
    headers: Vec<(String, String)>,
    options: &'a Value,
}

impl Onboarding<'_> {
    async fn run(&self, host: &impl Host, signal: &AbortSignal, body: &Value) -> Result<Value, Value> {
        let base = &self.base;
        let request = post(format!("{base}/v1internal:onboardUser"), &self.headers, body);
        let mut status = http::request_json(host, signal, self.options, request).await?;
        if done(&status) {
            return Ok(status);
        }
        let name = required(status.get("name"), "onboarding operation name")
            .map_err(Fault::task_value)?
            .to_owned();
        if !operation_name(&name) {
            return Err(
                Fault::sdk("MALFORMED_RESPONSE", "Antigravity returned an invalid operation name").task_value(),
            );
        }
        for _ in 0..10 {
            signal.race(host.sleep(1000, signal)).await.map_err(host_error)?;
            let request = HttpRequest {
                url: format!("{base}/v1internal/{name}"),
                method: "GET".into(),
                headers: self.headers.clone(),
                body: None,
            };
            status = http::request_json(host, signal, self.options, request).await?;
            if done(&status) {
                break;
            }
        }
        Ok(status)
    }
}

fn post(url: String, headers: &[(String, String)], body: &Value) -> HttpRequest {
    HttpRequest {
        url,
        method: "POST".into(),
        headers: headers.to_vec(),
        body: Some(body.to_string().into_bytes()),
    }
}

fn done(status: &Value) -> bool {
    status.get("done") == Some(&Value::Bool(true))
}

fn operation_name(name: &str) -> bool {
    let mut parts = name.rsplit('/');
    let resource = parts.next();
    resource.is_some_and(resource_component) && parts.next() == Some("operations") && parts.all(resource_component)
}

fn resource_component(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn invalid_state() -> Value {
    Fault::sdk(
        "ANTIGRAVITY_AUTH_STATE_INVALID",
        "Antigravity callback state is invalid, expired, or already used",
    )
    .task_value()
}

pub(super) async fn complete(
    host: &impl Host,
    signal: &AbortSignal,
    input: &Value,
    storage: Storage<'_>,
) -> Result<Value, Value> {
    let auth = input.get("authorization").unwrap_or(&Value::Null);
    let options = input.get("options").unwrap_or(&Value::Null);
    let states = array(input, "states");
    let age = host.now_ms() - auth.get("createdAt").and_then(Value::as_f64).unwrap_or(f64::NAN);
    if states.len() != 1 || states.first() != auth.get("state") || age > 900_000.0 {
        return Err(invalid_state());
    }
    if storage.consumed(host, signal).await? {
        return Err(invalid_state());
    }
    if input.get("denied") == Some(&Value::Bool(true)) {
        return Err(Fault::sdk("ANTIGRAVITY_AUTH_DENIED", "Google sign-in was declined or failed").task_value());
    }
    let codes = array(input, "codes");
    if codes.len() != 1 {
        return Err(Fault::sdk("ANTIGRAVITY_AUTH_FAILED", "Google sign-in returned no unique code").task_value());
    }
    let code = required(codes.first(), "authorization code").map_err(Fault::task_value)?;
    let revision = match input.get("expectedRevision") {
        Some(revision) => revision.clone(),
        None => storage
            .read(host, signal)
            .await?
            .get("revision")
            .cloned()
            .unwrap_or_default(),
    };
    let mut exchange_options = options.clone();
    include(&mut exchange_options, "clientId", auth.get("clientId"));
    let tokens = exchange(
        host,
        signal,
        &exchange_options,
        &json!({ "code": code, "grant_type": "authorization_code",
        "redirect_uri": auth.get("redirectUri"), "code_verifier": auth.get("verifier") }),
    )
    .await?;
    let access = text(&tokens, "access_token");
    let project_id = project(host, signal, access, options).await?;
    let account = account(host, signal, access, options).await?;
    let id = uuid(host).map_err(host_error)?;
    let obtained = storage.timestamp(host, signal).await?;
    let mut file = json!({ "version": 1, "loginId": id, "tokens": tokens, "projectId": project_id,
        "clientId": auth.get("clientId"), "obtainedAt": obtained });
    include(&mut file, "account", account.as_ref());
    storage
        .commit(host, signal, json!({ "value": file, "expectedRevision": revision }))
        .await?;
    let mut result = json!({ "projectId": project_id });
    include(&mut result, "account", account.as_ref());
    Ok(result)
}

async fn account(
    host: &impl Host,
    signal: &AbortSignal,
    access: &str,
    options: &Value,
) -> Result<Option<Value>, Value> {
    match http::request_json(
        host,
        signal,
        options,
        HttpRequest {
            url: http::option(options, "userInfoUrl", USER_INFO_URL).into(),
            method: "GET".into(),
            headers: vec![("authorization".into(), format!("Bearer {access}"))],
            body: None,
        },
    )
    .await
    {
        Ok(identity) => Ok(raw_text(&identity, "email").map(|email| json!({ "email": email }))),
        Err(error)
            if signal.reason().is_none()
                && (text(&error, "code") == "TRANSPORT"
                    || error
                        .get("details")
                        .and_then(|details| details.get("status"))
                        .and_then(Value::as_u64)
                        .is_some_and(|status| status >= 500)) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

pub(super) async fn revision(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    Ok(call(host, signal, "read", Value::Null)
        .await?
        .get("revision")
        .cloned()
        .unwrap_or_default())
}

pub(super) async fn call(host: &impl Host, signal: &AbortSignal, callback: &str, input: Value) -> Result<Value, Value> {
    signal
        .race(host.call(callback, input, signal))
        .await
        .map_err(host_error)
}
