use super::{catalog::put, nonempty, text};
use serde_json::{Value, json};
use std::sync::LazyLock;

const LOGIN: &str = "npm run provider:copilot:login-device";
const FAILED: &str = "COPILOT_TOKEN_EXCHANGE_FAILED";
const REJECTED: &str = "COPILOT_CREDENTIAL_REJECTED";
const TENANT: &str = "COPILOT_TENANT_UNSUPPORTED";
const EDITOR: &str = "COPILOT_EDITOR_HEADERS_MISSING";

fn positive(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
}

fn malformed(message: &str) -> Value {
    fault("COPILOT_TOKEN_MALFORMED", "permanent", message, None)
}

pub(crate) fn parse(text: &str) -> Result<Value, Value> {
    let body: Value = crate::service_reply::Reply::Grant
        .read(text)
        .map_err(|_| malformed("the Copilot token-exchange response was not JSON"))?;
    if !body.is_object() {
        return Err(malformed("the Copilot token-exchange response was not a JSON object"));
    }
    let token =
        nonempty(body.get("token")).ok_or_else(|| malformed("the Copilot token-exchange response carried no token"))?;
    let expires = positive(body.get("expires_at")).ok_or_else(|| {
        malformed(concat!(
            "the Copilot token-exchange response carried no readable expires_at; ",
            "this SDK does not invent a token lifetime",
        ))
    })?;
    let mut result = json!({ "token": token, "expiresAtMs": expires * 1_000.0 });
    if let Some(refresh) = positive(body.get("refresh_in")) {
        put(&mut result, "refreshInSeconds", json!(refresh));
    }
    if let Some(endpoint) = nonempty(body.pointer("/endpoints/api")) {
        put(&mut result, "declaredApiEndpoint", json!(endpoint));
    }
    Ok(result)
}

pub(super) fn fault(code: &str, kind: &str, message: impl Into<String>, cause: Option<Value>) -> Value {
    json!({ "type": "CopilotTokenExchangeError", "code": code, "kind": kind, "message": message.into(),
        "cause": cause })
}

pub(crate) fn transport(host: &str, cause: Value) -> Value {
    fault(
        FAILED,
        "transient",
        format!("Copilot token exchange could not reach {host}; the request failed before a response"),
        Some(cause),
    )
}

pub(crate) fn status(status: u16, host: &str, body: Option<String>) -> Value {
    let cause = body
        .filter(|body| !body.is_empty())
        .map(|body| json!({ "type": "Error", "message": body }));
    match status {
        404 => fault(TENANT, "permanent", tenant_message(host), cause),
        401 => fault(
            REJECTED,
            "permanent",
            format!(
                "the Copilot token-exchange surface rejected the stored GitHub credential \
             (HTTP 401); run `{LOGIN}` to sign in again"
            ),
            cause,
        ),
        403 => fault(
            REJECTED,
            "permanent",
            format!(
                "the Copilot token-exchange surface refused this credential type (HTTP 403). \
             It accepts only a token minted by an OAuth App on GitHub's allowlist: a \
             personal access token cannot be used here, and neither can a token from an \
             OAuth App that is not allowlisted. Run `{LOGIN}` to sign in with the supported client."
            ),
            cause,
        ),
        status => fault(
            FAILED,
            if status == 429 || status >= 500 {
                "transient"
            } else {
                "permanent"
            },
            format!("Copilot token exchange failed (HTTP {status})"),
            cause,
        ),
    }
}

pub(crate) fn tenant(host: &str) -> Value {
    let lower = host.to_lowercase();
    let normalized = lower.strip_suffix('.').unwrap_or(&lower);
    if normalized == "ghe.com" || normalized.ends_with(".ghe.com") {
        fault(TENANT, "permanent", tenant_message(host), None)
    } else {
        Value::Null
    }
}

fn tenant_message(host: &str) -> String {
    format!(
        "'{host}' is a GitHub data-residency tenant, which does not provide the Copilot \
         token-exchange surface; use a github.com account for this provider"
    )
}

pub(crate) fn redact(raw: &str, secrets: Option<&Value>) -> String {
    secrets
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|secret| !secret.is_empty())
        .fold(raw.to_owned(), |body, secret| body.replace(secret, "[REDACTED]"))
}

pub(super) fn missing_editor_header(input: &Value) -> bool {
    input.get("status").and_then(Value::as_u64) == Some(400) && editor_complaint(text(input.get("detail")))
}

pub(crate) fn editor_complaint(detail: &str) -> bool {
    static HEADER: LazyLock<Option<regex::Regex>> =
        LazyLock::new(|| regex::Regex::new(r"editor[\s\u{feff}_-]*(?:plugin[\s\u{feff}_-]*)?version").ok());
    static EDITOR_WORD: LazyLock<Option<regex::Regex>> = LazyLock::new(|| regex::Regex::new(r"(?-u)\beditor\b").ok());
    let detail = detail.to_lowercase();
    HEADER.as_ref().is_some_and(|regex| regex.is_match(&detail))
        || EDITOR_WORD.as_ref().is_some_and(|regex| regex.is_match(&detail))
            && [
                "missing",
                "required",
                "absent",
                "invalid",
                "unsupported",
                "unrecognized",
                "unrecognised",
                "header",
            ]
            .iter()
            .any(|word| detail.contains(word))
}

pub(crate) fn editor_diagnostic(detail: &str) -> String {
    json!({ "error": { "code": EDITOR, "message": format!(
        "the Copilot endpoint rejected this request for a missing or unaccepted editor \
         header. Both `Editor-Version` and `Editor-Plugin-Version` are mandatory; configure \
         them with the `editorHeaders` option (`editorVersion`, `editorPluginVersion`), whose \
         defaults are the exported COPILOT_EDITOR_VERSION and \
         COPILOT_EDITOR_PLUGIN_VERSION constants. The endpoint said: {detail}"
    ) } })
    .to_string()
}
