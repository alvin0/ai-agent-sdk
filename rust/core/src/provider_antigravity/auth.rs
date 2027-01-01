use super::store::Storage;
use super::{host_error, include, oauth, object, required, text, trim};
use crate::io::{AbortSignal, Host};
use crate::provider_http::policy::{Fault, Host as PolicyHost};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(crate) fn validate(value: &Value) -> Result<Value, Fault> {
    let file = object(value)?;
    let tokens = object(file.get("tokens").unwrap_or(&Value::Null))?;
    if file.get("version").and_then(Value::as_f64) != Some(1.0)
        || tokens
            .get("expires_at")
            .and_then(Value::as_f64)
            .is_none_or(|number| !number.is_finite())
    {
        return Err(Fault::sdk(
            "ANTIGRAVITY_AUTH_INVALID",
            "Antigravity credentials are invalid; sign in again",
        ));
    }
    for (field, label) in [
        ("access_token", "stored access token"),
        ("refresh_token", "stored refresh token"),
    ] {
        required(tokens.get(field), label)?;
    }
    for (field, label) in [
        ("projectId", "stored project"),
        ("clientId", "stored OAuth client"),
        ("obtainedAt", "stored login time"),
    ] {
        required(file.get(field), label)?;
    }
    Ok(Value::Null)
}

pub(super) fn store(host: &mut PolicyHost<'_>, input: &Value) -> Result<Value, Fault> {
    if input != &Value::Bool(true)
        || host.call("descriptor", json!("kind"))? != "credential-store"
        || host.call("descriptor", json!("apiVersion"))?.as_f64() != Some(1.0)
    {
        return Err(Fault::type_error("Antigravity requires a revisioned credential store"));
    }
    let read = host.call("descriptor", json!("read"))?;
    let commit = host.call("descriptor", json!("commit"))?;
    let id = host.call("descriptor", json!("id"))?;
    let label = host.call("descriptor", json!("label"))?;
    if read != true || commit != true {
        return Err(Fault::type_error("Invalid Antigravity credential store methods"));
    }
    let identity = |value: &Value| {
        value
            .as_str()
            .is_some_and(|text| !text.is_empty() && text.encode_utf16().count() <= 1024)
    };
    if !identity(&id) || !identity(&label) {
        return Err(Fault::type_error("Invalid Antigravity credential store identity"));
    }
    Ok(json!({ "id": id, "label": label }))
}

pub(super) fn compare_revision(input: &Value) -> Result<Value, Fault> {
    let revision = input.get("revision").unwrap_or(&Value::Null);
    check_revision(input.get("expectedRevision"), Some(revision))?;
    Ok(Value::Null)
}

pub(super) fn check_revision<T: PartialEq>(actual: T, expected: T) -> Result<(), Fault> {
    if actual != expected {
        return Err(Fault::sdk(
            "ANTIGRAVITY_CREDENTIAL_REVISION_CONFLICT",
            "Antigravity credential revision changed before commit",
        ));
    }
    Ok(())
}

fn assert_client(file: &Value, options: &Value) -> Result<(), Fault> {
    if options
        .get("clientId")
        .is_some_and(|client| Some(client) != file.get("clientId"))
    {
        return Err(Fault::sdk(
            "ANTIGRAVITY_AUTH_INVALID",
            "Antigravity OAuth client changed; sign in again",
        ));
    }
    Ok(())
}

fn current(host: &impl Host, file: &Value) -> bool {
    file.get("tokens")
        .and_then(|tokens| tokens.get("expires_at"))
        .and_then(Value::as_f64)
        .is_some_and(|expires| expires > host.now_ms() + 60_000.0)
}

pub(super) async fn resolve(host: &impl Host, signal: &AbortSignal, options: &Value) -> Result<Value, Value> {
    let snapshot = oauth::call(host, signal, "read", Value::Null).await?;
    match admit(host, options, snapshot)? {
        Action::Current(file) => Ok(file),
        Action::Renew(input) => oauth::call(host, signal, "refresh", input).await,
    }
}

pub(super) enum Action {
    Current(Value),
    Renew(Value),
}

pub(super) fn admit(host: &impl Host, options: &Value, snapshot: Value) -> Result<Action, Value> {
    if snapshot.is_null() {
        return Err(Fault::sdk(
            "MISSING_CREDENTIAL",
            "No Antigravity credentials; run ai-agent-sdk-antigravity-login to sign in",
        )
        .task_value());
    }
    let file = snapshot.get("value").unwrap_or(&Value::Null);
    validate(file)
        .and_then(|_| assert_client(file, options))
        .map_err(Fault::task_value)?;
    if current(host, file) {
        return Ok(Action::Current(file.clone()));
    }
    let login = file
        .get("loginId")
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(|| {
            let refresh = file.get("tokens").map_or("", |tokens| text(tokens, "refresh_token"));
            json!(format!("{:x}", Sha256::digest(refresh.as_bytes())))
        });
    Ok(Action::Renew(
        json!({"value":file,"revision":snapshot.get("revision"),"loginId":login}),
    ))
}

struct Refresh<'a> {
    options: &'a Value,
    file: &'a Value,
    login: &'a Value,
    revision: &'a Value,
}

impl Refresh<'_> {
    async fn commit(&self, host: &impl Host, signal: &AbortSignal, storage: &Storage<'_>) -> Result<Value, Value> {
        let mut options = self.options.clone();
        include(&mut options, "clientId", self.file.get("clientId"));
        let tokens = oauth::exchange(
            host,
            signal,
            &options,
            &json!({ "grant_type": "refresh_token",
            "refresh_token": self.file.get("tokens").and_then(|tokens| tokens.get("refresh_token")) }),
        )
        .await?;
        let mut updated = self.file.clone();
        include(&mut updated, "loginId", Some(self.login));
        include(&mut updated, "tokens", Some(&tokens));
        let commit = json!({ "expectedRevision": self.revision, "value": updated });
        storage.commit(host, signal, commit).await?;
        Ok(updated)
    }

    fn winner(&self, host: &impl Host, snapshot: &Value) -> Result<Value, Value> {
        if let Some(value) = snapshot.get("value") {
            validate(value)
                .and_then(|_| assert_client(value, self.options))
                .map_err(Fault::task_value)?;
            let account = |value: &Value| value.get("account").and_then(|account| account.get("email")).cloned();
            if value.get("loginId") == Some(self.login)
                && ["obtainedAt", "clientId", "projectId"]
                    .into_iter()
                    .all(|key| value.get(key) == self.file.get(key))
                && account(value) == account(self.file)
                && current(host, value)
            {
                return Ok(value.clone());
            }
        }
        Err(Fault::sdk(
            "ANTIGRAVITY_AUTH_INVALID",
            "Antigravity credentials changed during refresh",
        )
        .task_value())
    }
}

pub(super) async fn refresh(
    host: &impl Host,
    signal: &AbortSignal,
    input: &Value,
    storage: Storage<'_>,
) -> Result<Value, Value> {
    let refresh = Refresh {
        options: input.get("options").unwrap_or(&Value::Null),
        file: input.get("value").unwrap_or(&Value::Null),
        login: input.get("loginId").unwrap_or(&Value::Null),
        revision: input.get("revision").unwrap_or(&Value::Null),
    };
    let latest = storage.read(host, signal).await?;
    if latest.get("revision") != Some(refresh.revision) {
        return refresh.winner(host, &latest);
    }
    let error = match refresh.commit(host, signal, &storage).await {
        Ok(updated) => return Ok(updated),
        Err(error) => error,
    };
    if let Some(reason) = signal.reason() {
        return Err(host_error(crate::io::HostError::Aborted(reason)));
    }
    let latest = storage.read(host, signal).await?;
    if latest.get("revision") == Some(refresh.revision) {
        return Err(error);
    }
    refresh.winner(host, &latest)
}

pub(super) fn required_string<'a>(value: Option<&'a Value>, label: &str) -> Result<&'a str, Fault> {
    value
        .and_then(Value::as_str)
        .filter(|value| !trim(value).is_empty() && value.encode_utf16().count() <= 65_536)
        .ok_or_else(|| {
            Fault::sdk(
                "MALFORMED_RESPONSE",
                format!("Antigravity {label} is missing or invalid"),
            )
        })
}
