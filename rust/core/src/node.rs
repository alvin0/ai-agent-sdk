//! Portable policies and effects for the SDK's Node packages.

pub(crate) mod antigravity_paths;
pub mod auth;
mod auth_browser;
mod auth_cli;
mod auth_http2;
mod auth_http2_defaults;
pub(crate) mod http2_settings;
pub use http2_settings::Http2Settings;
pub mod auth_oauth_environment;
pub(crate) mod auth_paths;
pub mod hooks;
pub mod instructions;
mod instructions_defaults;
pub mod mcp_client;
pub mod mcp_server;
pub mod skill_fs;

use crate::io::{
    AbortSignal, Host, Value,
    bridge::{BridgeTask, PolicyEffect, PolicyResult, SyncEffects, policy_fault},
};

pub fn policy(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    if let Some(operation) = operation.strip_prefix("instructions.") {
        return instructions::policy(operation, input, effect);
    }
    if let Some(operation) = operation.strip_prefix("auth.cli.") {
        return auth_cli::policy(operation, input);
    }
    if let Some(operation) = operation.strip_prefix("auth.http2.") {
        return auth_http2::policy(operation, input);
    }
    if let Some(operation) = operation.strip_prefix("auth.browser.") {
        return auth_browser::policy(operation, input, effect);
    }
    if let Some(operation) = operation.strip_prefix("auth.") {
        return auth::policy(operation, input, effect);
    }
    if let Some(operation) = operation.strip_prefix("hooks.") {
        return hooks::policy(operation, input, effect);
    }
    if let Some(operation) = operation.strip_prefix("mcpServer.") {
        return mcp_server::policy(operation, input);
    }
    if let Some(operation) = operation.strip_prefix("skillFs.") {
        return skill_fs::policy(operation, input);
    }
    Err(policy_fault("Error", format!("Unknown Node policy: {operation}")))
}

pub async fn run(host: &impl Host, operation: &str, input: Value, signal: &AbortSignal) -> PolicyResult {
    if let Some(operation) = operation.strip_prefix("skillFs.") {
        return skill_fs::run(host, operation, &input, signal).await;
    }
    if let Some(operation) = operation.strip_prefix("instructions.") {
        return instructions::run(host, operation, &input, signal).await;
    }
    if operation == "hooks.http" {
        return hooks::http(host, &input, signal).await;
    }
    if operation == "auth.cli.run" {
        return auth_cli::run(host, &input, signal).await;
    }
    if operation == "auth.http2.fetch" {
        return auth_http2::run(host, &input, signal).await;
    }
    if operation == "auth.browser.wait" {
        return auth_browser::wait(host, &input, signal).await;
    }
    if let Some(operation) = operation.strip_prefix("auth.") {
        return auth::run(host, operation, &input, signal).await;
    }
    if let Some(operation) = operation.strip_prefix("mcpServer.") {
        return mcp_server::run(host, operation, &input, signal).await;
    }
    Err(policy_fault("Error", format!("Unknown Node task: {operation}")))
}

pub fn task(operation: String, input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    Ok(BridgeTask::new(sync, |host, signal| async move {
        run(&host, &operation, input, &signal).await
    })
    .with_js_utf16(true))
}

pub(crate) fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn put(input: &mut Value, key: &str, value: Value) {
    if let Some(object) = input.as_object_mut() {
        object.insert(key.to_owned(), value);
    }
}
