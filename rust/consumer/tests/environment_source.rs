//! Verify lazy resolution and transport checks with invented values and a private child environment.
mod login_home;
use ai_agent_sdk::{
    Cancel, Error,
    runtime::{EnvCredential, assert_usable_api_key, normalize_api_key},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::process::Command;

type Test = Result<(), Box<dyn std::error::Error>>;
const NAME: &str = "SDK_PARITY_FIXTURE_T5_ENV_4912";

#[derive(Deserialize)]
struct Fixture {
    id: String,
    invalid: Value,
    resolutions: Vec<Read>,
    checks: Vec<Check>,
}
#[derive(Deserialize)]
struct Read {
    raw: Option<String>,
    result: Value,
}
#[derive(Deserialize)]
struct Check {
    raw: String,
    normalized: Value,
    result: Value,
}

fn result(value: Result<String, Error>) -> Value {
    match value {
        Ok(value) => json!({"value":value}),
        Err(Error::Model { code, message, .. }) => json!({"code":code,"message":message}),
        Err(Error::Config { message }) => json!({"code":null,"message":message}),
        Err(_) => Value::Null,
    }
}

#[test]
fn fresh_reads_and_normalization_match_env_credential() -> Test {
    let fixture: Fixture = serde_json::from_str(include_str!("environment_source.json"))?;
    let source = EnvCredential::new(NAME)?;
    assert_eq!(source.id(), fixture.id);
    assert_eq!(
        result(EnvCredential::new(" \t ").map(|s| s.id().to_owned())),
        fixture.invalid
    );
    let signal = Cancel::new();
    for row in fixture.resolutions {
        let mut calls = 0;
        let read = source.resolve_with(&signal, |key| {
            calls += 1;
            assert_eq!(key, NAME);
            row.raw
        });
        assert_eq!(calls, 1);
        assert_eq!(result(read), row.result);
    }
    for row in fixture.checks {
        let verdict = match normalize_api_key(&row.raw) {
            Ok(value) => json!({"ok":true,"value":value}),
            Err(reason) => json!({"ok":false,"reason":reason}),
        };
        assert_eq!(verdict, row.normalized);
        assert_eq!(
            result(assert_usable_api_key(&row.raw, "demo", NAME).map(String::from)),
            row.result
        );
    }
    signal.cancel("end");
    let mut calls = 0;
    let cancelled = source.resolve_with(&signal, |_| {
        calls += 1;
        None
    });
    assert!(matches!(cancelled, Err(Error::Cancelled { .. })));
    assert_eq!(calls, 0);
    Ok(())
}

#[test]
fn isolated_source_reads_only_the_selected_variable() -> Test {
    if std::env::args().any(|arg| arg == "--exact") && std::env::var_os("T5_ISOLATED_ENV_CHILD").is_some() {
        let source = EnvCredential::new(NAME)?;
        assert_eq!(source.resolve(&Cancel::new())?, "test-credential");
        return Ok(());
    }
    let home = login_home::Home::create()?;
    let result = Command::new(std::env::current_exe()?)
        .env_clear()
        .env("HOME", &home.0)
        .env("T5_ISOLATED_ENV_CHILD", "1")
        .env(NAME, "test-credential")
        .args(["--exact", "isolated_source_reads_only_the_selected_variable"])
        .output()?;
    assert!(result.status.success());
    Ok(())
}
