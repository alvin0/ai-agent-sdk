use super::{catalog::put, http, nonempty, number, text};
use crate::io::{AbortSignal, Host};
use serde_json::{Value, json};

const MAX_WAIT_MS: f64 = 900_000.0;
const LOGIN: &str = "npm run provider:copilot:login-device";

pub(super) async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let result = if input.get("device").and_then(Value::as_str) == Some("code") {
        code(host, signal, input).await
    } else {
        poll(host, signal, input, &mut Callback { host, signal }).await
    };
    if signal.reason().is_some() {
        return Err(failure("aborted", "the device login was cancelled", None));
    }
    result
}

async fn code(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    read_code(host, signal, input, async |uri| {
        host.call("verificationUrl", json!(uri), signal)
            .await
            .map_err(http::effect_error)
    })
    .await
}

pub(super) async fn read_code(
    host: &impl Host,
    signal: &AbortSignal,
    input: &Value,
    verify: impl AsyncFnOnce(&str) -> Result<Value, Value>,
) -> Result<Value, Value> {
    let reply = request(host, signal, input, "the device-code endpoint").await?;
    let body = successful(&reply, "the device-code endpoint")?;
    let verification_url = verify(required(body, "verification_uri")?).await?;
    Ok(json!({
        "verificationUrl": verification_url,
        "userCode": required(body, "user_code")?,
        "deviceCode": required(body, "device_code")?,
        "intervalSeconds": seconds(body.get("interval"), 5.0),
        "expiresInSeconds": seconds(body.get("expires_in"), MAX_WAIT_MS / 1_000.0),
    }))
}

pub(super) trait Effects {
    async fn now(&self) -> Result<f64, Value>;
    async fn report(&mut self, elapsed: f64, interval: f64);
    async fn sleep(&self, delay: f64) -> Result<(), Value>;
}

struct Callback<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<H: Host> Effects for Callback<'_, H> {
    async fn now(&self) -> Result<f64, Value> {
        clock(self.host, self.signal).await
    }

    async fn report(&mut self, elapsed: f64, interval: f64) {
        let _ = self.host.call("poll", json!([elapsed, interval]), self.signal).await;
    }

    async fn sleep(&self, delay: f64) -> Result<(), Value> {
        self.host
            .call("sleep", json!(delay), self.signal)
            .await
            .map(|_| ())
            .map_err(http::effect_error)
    }
}

pub(super) async fn poll(
    host: &impl Host,
    signal: &AbortSignal,
    input: &Value,
    effects: &mut impl Effects,
) -> Result<Value, Value> {
    let code = input.get("code").unwrap_or(&Value::Null);
    let start = effects.now().await?;
    let deadline = start + MAX_WAIT_MS.min(number(code.get("expiresInSeconds")) * 1_000.0);
    let mut interval = number(code.get("intervalSeconds"));
    loop {
        let now = effects.now().await?;
        if now >= deadline {
            return Err(timeout(start, effects.now().await?));
        }
        let elapsed = effects.now().await? - start;
        effects.report(elapsed, interval).await;
        let reply = request(host, signal, input, "the device-token endpoint").await?;
        let body = reply.get("json").unwrap_or(&Value::Null);
        let error = body.get("error").and_then(Value::as_str);
        match error {
            Some("authorization_pending" | "slow_down") => {
                let increment = if error == Some("slow_down") { 5.0 } else { 0.0 };
                interval = (interval + increment).max(seconds(body.get("interval"), 0.0));
                let remaining = deadline - effects.now().await?;
                if remaining <= 0.0 {
                    return Err(timeout(start, effects.now().await?));
                }
                effects.sleep((interval * 1_000.0).min(remaining)).await?;
            }
            error => return token(&reply, error),
        }
    }
}

async fn clock(host: &impl Host, signal: &AbortSignal) -> Result<f64, Value> {
    signal
        .race(host.call("clock", Value::Null, signal))
        .await
        .map(|value| number(Some(&value)))
        .map_err(http::effect_error)
}

async fn request(host: &impl Host, signal: &AbortSignal, input: &Value, label: &str) -> Result<Value, Value> {
    let response = http::dispatch(host, signal, input).await.map_err(|error| {
        let stage = error.get("stage").and_then(Value::as_str);
        let message = if stage == Some("body") {
            format!("{label} returned a response beyond the configured limits")
        } else {
            format!("{label} could not be reached")
        };
        failure("failed", message, Some(error))
    })?;
    let raw = text(response.get("body"));
    let mut reply = json!({ "ok": response.get("ok"), "status": response.get("status") });
    match crate::service_reply::Reply::Grant.read(raw) {
        Ok(json) if json.is_object() => put(&mut reply, "json", json),
        _ => put(
            &mut reply,
            "parseError",
            json!({
                "type": "Error", "message": format!("{label} returned invalid JSON or a non-object body"),
            }),
        ),
    }
    Ok(reply)
}

fn token(reply: &Value, error: Option<&str>) -> Result<Value, Value> {
    match error {
        Some("access_denied") => {
            return Err(failure(
                "denied",
                format!("the device login was denied on GitHub; run `{LOGIN}` again if you did mean to approve it"),
                None,
            ));
        }
        Some("expired_token") => {
            return Err(failure(
                "expired",
                format!("the device code expired before it was approved; run `{LOGIN}` again to request a new code"),
                None,
            ));
        }
        Some(error) => {
            return Err(failure(
                "failed",
                format!(
                    "the device-token endpoint refused the request ({error}, HTTP {})",
                    status(reply)
                ),
                None,
            ));
        }
        None => {}
    }
    let body = successful(reply, "the device-token endpoint")?;
    let mut result = json!({ "accessToken": required(body, "access_token")? });
    for (source, target) in [("token_type", "tokenType"), ("scope", "scope")] {
        if let Some(field) = nonempty(body.get(source)) {
            put(&mut result, target, json!(field));
        }
    }
    let mut account = serde_json::Map::new();
    for key in ["login", "name"] {
        if let Some(field) = nonempty(body.get(key)) {
            account.insert(key.into(), json!(field));
        }
    }
    if let Some(id) = body
        .get("id")
        .filter(|value| value.as_f64().is_some_and(f64::is_finite))
    {
        account.insert("id".into(), id.clone());
    }
    if !account.is_empty() {
        put(&mut result, "account", Value::Object(account));
    }
    Ok(result)
}

fn status(reply: &Value) -> u64 {
    reply.get("status").and_then(Value::as_u64).unwrap_or_default()
}

fn successful<'a>(reply: &'a Value, label: &str) -> Result<&'a Value, Value> {
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(reply.get("json").unwrap_or(&Value::Null))
    } else {
        Err(failure(
            "failed",
            format!("{label} failed (HTTP {})", status(reply)),
            reply.get("parseError").cloned(),
        ))
    }
}

fn required<'a>(body: &'a Value, key: &str) -> Result<&'a str, Value> {
    nonempty(body.get(key))
        .ok_or_else(|| failure("failed", format!("the device flow response omitted \"{key}\""), None))
}

fn seconds(value: Option<&Value>, fallback: f64) -> f64 {
    let parsed = value.and_then(Value::as_str).map_or_else(
        || number(value),
        |value| {
            let value = crate::provider_http::policy::js_trim(value);
            let digits = value.trim_start_matches('+');
            let end = digits.bytes().take_while(u8::is_ascii_digit).count();
            digits
                .get(..end)
                .and_then(|value| value.parse().ok())
                .unwrap_or(f64::NAN)
        },
    );
    if parsed.is_finite() && parsed > 0.0 {
        parsed
    } else {
        fallback
    }
}

fn timeout(started: f64, now: f64) -> Value {
    let seconds = ((now - started) / 1_000.0 + 0.5).floor();
    failure(
        "timeout",
        format!("the device login was not approved within {seconds}s (bound: 15 minutes); run `{LOGIN}` again"),
        None,
    )
}

pub(super) fn failure(reason: &str, message: impl Into<String>, cause: Option<Value>) -> Value {
    json!({ "type": "CopilotDeviceLoginError", "reason": reason, "message": message.into(), "cause": cause })
}

pub(super) fn request_body(input: &Value) -> Option<String> {
    let client = json!(input.get("clientId"));
    match input.get("device").and_then(Value::as_str) {
        Some("code") => {
            let scope = json!(input.get("scope"));
            Some(format!(r#"{{"client_id":{client},"scope":{scope}}}"#))
        }
        Some("token") => {
            let code = json!(input.pointer("/code/deviceCode"));
            let grant = "urn:ietf:params:oauth:grant-type:device_code";
            Some(format!(
                r#"{{"client_id":{client},"device_code":{code},"grant_type":"{grant}"}}"#
            ))
        }
        _ => input.get("body").and_then(Value::as_str).map(str::to_owned),
    }
}
