//! File access for Rust applications and callback access for the JS binding.
use super::oauth;
use crate::{
    composition::login::{AntigravityFile, LoginError, transactions::LoginPlan},
    io::{AbortSignal, Host},
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};

type Reply = Result<Value, Value>;

pub(super) enum Storage<'a> {
    Binding,
    File(&'a LoginPlan<AntigravityFile>),
    Browser {
        plan: &'a LoginPlan<AntigravityFile>,
        consumed: &'a AtomicBool,
        date: fn() -> Result<String, LoginError>,
    },
}

fn failure(error: LoginError) -> Value {
    json!({"code":error.code,"message":error.message})
}

pub(super) fn document(mut raw: Value) -> Result<AntigravityFile, LoginError> {
    // The JS clock returns a Number. Rust stores whole Unix milliseconds.
    if let Some(expiry) = raw.pointer_mut("/tokens/expires_at")
        && let Some(milliseconds) = expiry.as_f64()
        && let Ok(value) = milliseconds.floor().to_string().parse::<u64>()
    {
        *expiry = json!(value);
    }
    serde_json::from_value(raw).map_err(|_| LoginError::host("Invalid Antigravity document"))
}

impl Storage<'_> {
    pub(super) async fn read(&self, host: &impl Host, signal: &AbortSignal) -> Reply {
        let plan = match self {
            Self::Binding => return oauth::call(host, signal, "read", Value::Null).await,
            Self::File(plan) | Self::Browser { plan, .. } => plan,
        };
        Ok(plan
            .read(host)
            .await
            .map_err(failure)?
            .map(|record| json!({"revision":record.revision,"value":record.value}))
            .unwrap_or_default())
    }

    pub(super) async fn commit(&self, host: &impl Host, signal: &AbortSignal, commit: Value) -> Reply {
        let plan = match self {
            Self::Binding => return oauth::call(host, signal, "commit", commit).await,
            Self::File(plan) | Self::Browser { plan, .. } => plan,
        };
        let value = commit.get("value").cloned().unwrap_or_default();
        let file = document(value).map_err(failure)?;
        let expected = commit.get("expectedRevision").and_then(Value::as_str);
        plan.commit(host, &file, expected).await.map_err(failure)?;
        Ok(Value::Null)
    }

    pub(super) async fn consumed(&self, host: &impl Host, signal: &AbortSignal) -> Result<bool, Value> {
        if let Self::Browser { consumed, .. } = self {
            return Ok(consumed.swap(true, Ordering::AcqRel));
        }
        Ok(oauth::call(host, signal, "consumeAuthorization", Value::Null).await? == true)
    }

    pub(super) async fn timestamp(&self, host: &impl Host, signal: &AbortSignal) -> Reply {
        if let Self::Browser { date, .. } = self {
            return date().map(Value::String).map_err(failure);
        }
        oauth::call(host, signal, "formatDate", json!(host.now_ms())).await
    }
}
