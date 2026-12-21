use crate::io::{
    AbortController, AbortSignal, Host, Value,
    bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault},
};
use serde_json::json;
use std::{future::Future, pin::pin, task::Poll};

use super::field;

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    field(input, key).as_str().unwrap_or_default()
}

fn error(code: &str, message: impl Into<String>) -> Value {
    json!({ "name": "AgentSdkError", "code": code, "message": message.into() })
}

fn title(input: &Value) -> &'static str {
    if field(input, "provider") == "codex" {
        "Codex"
    } else {
        "Antigravity"
    }
}

fn reply(input: &Value, status: u16, message: &str) -> Value {
    let title = title(input);
    let page = format!("<!doctype html><meta charset=\"utf-8\"><title>{title} sign-in</title><p>{message}</p>\n");
    json!({ "status": status, "page": page })
}

fn same_state(received: &str, expected: &str) -> bool {
    if received.len() != expected.len() {
        return false;
    }
    received
        .bytes()
        .zip(expected.bytes())
        .fold(0, |mask, (left, right)| mask | (left ^ right))
        == 0
}

fn dispatch(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let host = text(input, "host");
    let port = field(input, "port");
    if host != format!("localhost:{port}") && host != format!("127.0.0.1:{port}") {
        return Ok(reply(input, 421, "Misdirected request."));
    }
    if text(input, "method") != "GET" {
        return Ok(reply(input, 405, "Method not allowed."));
    }
    let url = effect("url", Value::Null)?;
    let path = text(&url, "pathname");
    let completing = field(input, "completing") == true;
    if path == "/cancel" {
        if field(input, "fromBrowser") == true {
            return Ok(reply(input, 403, "Forbidden."));
        }
        if completing {
            return Ok(reply(input, 409, "Sign-in is already being completed."));
        }
        let mut result = reply(input, 200, "Sign-in cancelled.");
        super::put(&mut result, "cancel", error("ABORTED", "browser login cancelled"));
        return Ok(result);
    }
    if path != text(input, "callbackPath") || !field(input, "state").is_string() {
        return Ok(reply(input, 404, "Not found."));
    }
    if completing {
        return Ok(reply(input, 409, "Sign-in is already being completed."));
    }
    let states = field(&url, "states").as_array();
    let state = states.and_then(|states| states.first()).and_then(Value::as_str);
    let duplicate = title(input) == "Antigravity" && states.is_some_and(|states| states.len() > 1);
    if duplicate || !state.is_some_and(|state| same_state(state, text(input, "state"))) {
        return Ok(reply(
            input,
            400,
            "This sign-in link does not belong to the login that is waiting.",
        ));
    }
    Ok(Value::Null)
}

fn unavailable(input: &Value) -> Value {
    let port = field(input, "port");
    if title(input) == "Codex" {
        error(
            "CODEX_AUTH_UNAVAILABLE",
            format!(
                concat!(
                    "port {} is in use: another Codex sign-in (this tool or the Codex CLI) may be ",
                    "waiting; finish or cancel it, or sign in with the device code instead"
                ),
                port
            ),
        )
    } else {
        error(
            "ANTIGRAVITY_AUTH_UNAVAILABLE",
            format!(
                concat!(
                    "port {} is in use: another Antigravity sign-in may be ",
                    "waiting; finish or cancel it, or retry with a registered loopback port"
                ),
                port
            ),
        )
    }
}

fn limits(input: &Value, key: &str, bounds: (u64, u64), fallback: u64) -> PolicyResult {
    let (min, max) = bounds;
    let Some(value) = input.get(key).filter(|value| !value.is_null()) else {
        return Ok(json!(fallback));
    };
    if value.as_u64().is_some_and(|value| (min..=max).contains(&value)) {
        return Ok(value.clone());
    }
    Err(policy_fault(
        "TypeError",
        format!("{key} must be an integer from {min} to {max}"),
    ))
}

pub fn policy(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "request" => dispatch(input, effect),
        "timeout" => limits(input, "timeoutMs", (1, 2_147_483_647), 900_000),
        "port" => limits(
            input,
            "port",
            (0, 65_535),
            if title(input) == "Codex" { 1455 } else { 51_121 },
        ),
        "unavailable" => Ok(unavailable(input)),
        "success" => Ok(reply(
            input,
            200,
            &format!(
                "Signed in to {}. You can close this tab and return to the terminal.",
                title(input)
            ),
        )),
        "failed" => Ok(reply(input, 400, "Sign-in failed. Return to the terminal for details.")),
        "badRequest" => Ok(reply(input, 400, "Bad request.")),
        "closed" => Ok(error("ABORTED", format!("{} login closed", title(input)))),
        _ => Err(policy_fault(
            "Error",
            format!("Unknown browser login policy: {operation}"),
        )),
    }
}

pub async fn wait(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    let timeout = field(input, "timeoutMs").as_u64().unwrap_or_default();
    let cleanup = AbortController::new().signal();
    let mut completion = pin!(host.call("node.auth.loopback.wait", Value::Null, &cleanup));
    let mut timer = pin!(host.sleep(timeout, &cleanup));
    let mut abort = pin!(signal.aborted());
    let failure = std::future::poll_fn(|cx| {
        if abort.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Ok(error("ABORTED", "browser login cancelled")));
        }
        if let Poll::Ready(result) = completion.as_mut().poll(cx) {
            return Poll::Ready(Err(result.map_err(callback_error)));
        }
        if timer.as_mut().poll(cx).is_ready() {
            let provider = title(input).to_ascii_uppercase();
            let seconds = timeout.saturating_add(500) / 1000;
            return Poll::Ready(Ok(error(
                &format!("{provider}_AUTH_TIMEOUT"),
                format!("browser login timed out after {seconds} s"),
            )));
        }
        Poll::Pending
    })
    .await;
    let failure = match failure {
        Ok(failure) => failure,
        Err(completed) => return completed,
    };
    if !host
        .call("node.auth.loopback.completing", Value::Null, &cleanup)
        .await
        .map_err(callback_error)?
        .as_bool()
        .unwrap_or(false)
    {
        return Err(failure);
    }
    let mut grace = pin!(host.sleep(timeout.min(60_000), &cleanup));
    std::future::poll_fn(|cx| {
        if let Poll::Ready(result) = completion.as_mut().poll(cx) {
            return Poll::Ready(result.map_err(callback_error));
        }
        if grace.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(failure.clone()));
        }
        Poll::Pending
    })
    .await
}
