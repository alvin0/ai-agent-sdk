use serde_json::{Value, json};

use crate::io::{AbortSignal, Host};

use super::{JsonField, dispatch::error, effects::call};

pub(super) fn unauthorized(input: &Value) -> Value {
    let kind = input.field("kind").as_str().unwrap_or("unknown");
    let (status, reason, retain) = classify(kind, input.field("capable").as_bool() == Some(true));
    json!({"status": status, "authorization": {"kind": kind, "reason": reason}, "retain": retain})
}

pub(super) fn classify(kind: &str, capable: bool) -> (&'static str, &'static str, bool) {
    let retain = kind == "oauth" && capable;
    let (status, reason) = match (kind, retain) {
        ("oauth", true) => ("oauth-authorization-required", "authorization-code-required"),
        ("bearer", _) => ("authentication-failed", "invalid-credentials"),
        _ => ("authentication-required", "credentials-required"),
    };
    (status, reason, retain)
}

pub(super) fn oauth_callback(input: &Value) -> Result<Value, Value> {
    let server = input.field("serverName").as_str().unwrap_or_default();
    let message = if input.field("closed").as_bool() == Some(true) {
        format!("MCP client '{server}' is closed")
    } else if input.field("pending").as_bool() != Some(true) {
        format!("MCP client '{server}' has no pending OAuth authorization")
    } else if input.field("matches").as_bool() != Some(true) {
        format!("MCP client '{server}' rejected an OAuth callback with mismatched state")
    } else if input.field("denied").as_bool() == Some(true) {
        format!("MCP client '{server}' OAuth authorization was denied or failed")
    } else {
        return Ok(Value::Null);
    };
    Err(error("Error", message))
}

pub(super) fn catalog_limit(input: &Value) -> Result<Value, Value> {
    let server = input.field("serverName").as_str().unwrap_or_default();
    let max_tools = input.field("maxTools").as_u64().unwrap_or_default();
    if input
        .field("count")
        .as_u64()
        .is_some_and(|count| !super::catalog::within(count, max_tools))
    {
        return Err(error(
            "RangeError",
            format!("MCP server '{server}' exceeds the {max_tools}-tool limit"),
        ));
    }
    let max_bytes = input.field("maxCatalogBytes").as_u64().unwrap_or_default();
    if input
        .field("bytes")
        .as_u64()
        .is_some_and(|count| !super::catalog::within(count, max_bytes))
    {
        return Err(error(
            "RangeError",
            format!("MCP server '{server}' catalog exceeds the {max_bytes}-byte limit"),
        ));
    }
    Ok(Value::Null)
}

pub(super) fn connect_admission(input: &Value) -> Result<Value, Value> {
    let server = input.field("serverName").as_str().unwrap_or_default();
    let status = input.field("status").as_str();
    let is_set = |field| input.field(field).as_bool() == Some(true);
    let action = if is_set("closed") {
        return Err(error("Error", format!("MCP client '{server}' is closed")));
    } else if is_set("active") && matches!(status, Some("ready" | "scope-authorization-required")) {
        "ready"
    } else if is_set("pending") {
        return Err(error(
            "Error",
            format!("MCP client '{server}' is waiting for its OAuth callback"),
        ));
    } else if is_set("connecting") {
        "join"
    } else if status == Some("reconnecting") {
        "reconnect"
    } else {
        "connect"
    };
    Ok(json!(action))
}

pub async fn finish_oauth(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    let exchange = call(host, "exchangeAuthorization", Value::Null, signal).await;
    call(host, "closeAuthorization", Value::Null, signal).await?;
    exchange?;
    call(host, "reconnectAuthorized", Value::Null, signal).await
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Cleanup {
    Terminate,
    Generation,
    Authorization,
    Connect,
    Catalog,
}

#[derive(Default)]
pub(crate) struct Pending {
    pub active: bool,
    pub terminable: bool,
    pub separate_authorization: bool,
    pub connecting: bool,
    pub syncing: bool,
}

impl Pending {
    pub fn actions(self) -> impl Iterator<Item = Cleanup> {
        [
            (self.active && self.terminable).then_some(Cleanup::Terminate),
            self.active.then_some(Cleanup::Generation),
            self.separate_authorization.then_some(Cleanup::Authorization),
            self.connecting.then_some(Cleanup::Connect),
            self.syncing.then_some(Cleanup::Catalog),
        ]
        .into_iter()
        .flatten()
    }
}

pub(super) fn cleanup_plan(input: &Value) -> Value {
    let pending = Pending {
        active: input.field("active") == true,
        terminable: input.field("terminable") == true,
        separate_authorization: input.field("separateAuthorization") == true,
        connecting: input.field("connecting") == true,
        syncing: input.field("syncing") == true,
    };
    json!(pending.actions().collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::{Cleanup, Pending};

    #[test]
    fn teardown_orders_transport_before_catalog_and_ignores_inactive_sessions() {
        let all = Pending {
            active: true,
            terminable: true,
            separate_authorization: true,
            connecting: true,
            syncing: true,
        };
        assert!(all.actions().eq([
            Cleanup::Terminate,
            Cleanup::Generation,
            Cleanup::Authorization,
            Cleanup::Connect,
            Cleanup::Catalog
        ]));
        let stale = Pending {
            terminable: true,
            syncing: true,
            ..Pending::default()
        };
        assert!(stale.actions().eq([Cleanup::Catalog]));
    }
}
