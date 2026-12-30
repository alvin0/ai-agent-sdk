//! Cross-read 0.1.19 login documents and exercise its exclusive-create revision contract.
use ai_agent_sdk::login::{AntigravityFile, CodexFile, CopilotFile, LoginDocument, LoginFile};
use serde::Deserialize;
use serde_json::Value;
use std::{fs, path::Path};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Row {
    id: String,
    text: String,
    record: Value,
    conflict: String,
}

mod login_home;
use login_home::Home;

async fn verify<T: LoginDocument>(home: &Path, row: Row) -> Test {
    let filename = home.join(format!("{}.json", row.id));
    fs::write(&filename, &row.text)?;
    let origin = LoginFile::<T>::at(&filename);
    let stored = origin.read().await?.ok_or("missing TypeScript login")?;
    let revision = row
        .record
        .get("revision")
        .and_then(Value::as_str)
        .ok_or("missing revision")?;
    assert_eq!(stored.revision, revision);
    assert_eq!(Some(&serde_json::to_value(&stored.value)?), row.record.get("value"));
    let destination = home.join(&row.id).join("auth.json");
    let output = LoginFile::<T>::at(&destination);
    assert!(output.read().await?.is_none());
    assert_eq!(output.commit(&stored.value, None).await?, revision);
    assert_eq!(fs::read_to_string(&destination)?, row.text);
    assert_eq!(output.revision().await?.as_deref(), Some(revision));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(home.join(&row.id))?.permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&destination)?.permissions().mode() & 0o777, 0o600);
    }
    verify_conflict(&output, &stored.value, revision, &row.conflict).await?;
    assert!(!home.join(&row.id).join("auth.json.lock").exists());
    Ok(())
}

async fn verify_conflict<T: LoginDocument>(output: &LoginFile<T>, value: &T, revision: &str, code: &str) -> Test {
    let error = output
        .commit(value, None)
        .await
        .err()
        .ok_or("overwrote existing grant")?;
    assert_eq!(error.code, code);
    assert_eq!(output.commit(value, Some(revision)).await?, revision);
    Ok(())
}

#[tokio::test]
async fn login_files_match_typescript() -> Test {
    let home = Home::create()?;
    let rows: Vec<Row> = serde_json::from_str(include_str!("login_files.json"))?;
    assert_eq!(rows.len(), 3);
    for row in rows {
        match row.id.as_str() {
            "codex" => verify::<CodexFile>(&home.0, row).await?,
            "copilot" => verify::<CopilotFile>(&home.0, row).await?,
            "antigravity" => verify::<AntigravityFile>(&home.0, row).await?,
            _ => return Err("unexpected provider".into()),
        }
    }
    Ok(())
}

#[tokio::test]
async fn another_process_cannot_commit_a_stale_refresh() -> Test {
    const MARKER: &str = "SDK_FIXTURE_REFRESH_PARTICIPANT";
    if let Ok(id) = std::env::var(MARKER) {
        return update_child(id).await;
    }
    let home = Home::create()?;
    let store = LoginFile::<CodexFile>::at(home.0.join("auth.json"));
    store.commit(&CodexFile::default(), None).await?;
    let spawn = |id: &str| -> std::io::Result<_> {
        std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "another_process_cannot_commit_a_stale_refresh"])
            .env(MARKER, id)
            .env("HOME", &home.0)
            .current_dir(&home.0)
            .stdout(std::process::Stdio::piped())
            .spawn()
    };
    let first = spawn("a")?;
    let second = spawn("b")?;
    wait_until(|| home.0.join("ready-a").exists() && home.0.join("ready-b").exists()).await?;
    fs::write(home.0.join("release"), "")?;
    let left = first.wait_with_output()?;
    let right = second.wait_with_output()?;
    assert!(left.status.success(), "{}", String::from_utf8_lossy(&left.stdout));
    assert!(right.status.success(), "{}", String::from_utf8_lossy(&right.stdout));
    let mut results = [
        fs::read_to_string(home.0.join("result-a"))?,
        fs::read_to_string(home.0.join("result-b"))?,
    ];
    results.sort();
    assert_eq!(results, ["CODEX_CREDENTIAL_REVISION_CONFLICT", "ok"]);
    assert!(!home.0.join("auth.json.lock").exists());
    Ok(())
}

async fn wait_until(check: impl Fn() -> bool) -> Test {
    use std::time::Duration;
    tokio::time::timeout(Duration::from_secs(10), async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    Ok(())
}

async fn update_child(id: String) -> Test {
    if !matches!(id.as_str(), "a" | "b") {
        return Err("unknown fixture process".into());
    }
    let directory = std::env::current_dir()?;
    if !directory.starts_with(std::env::temp_dir())
        || !directory
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("rust-login-test-"))
    {
        return Err("invalid scratch directory".into());
    }
    let store = LoginFile::<CodexFile>::at(directory.join("auth.json"));
    let mut record = store.read().await?.ok_or("missing grant")?;
    record.value.login_id = Some(id.clone());
    fs::write(directory.join(format!("ready-{id}")), "")?;
    wait_until(|| directory.join("release").exists()).await?;
    let outcome = store.commit(&record.value, Some(&record.revision)).await;
    let result = outcome.map_or_else(|e| e.code, |_| "ok".to_owned());
    fs::write(directory.join(format!("result-{id}")), result)?;
    Ok(())
}

#[tokio::test]
async fn invalid_grants_are_not_overwritten() -> Test {
    let home = Home::create()?;
    let path = home.0.join("auth.json");
    let store = LoginFile::<CodexFile>::at(&path);
    for (source, message) in [
        (
            "{".to_owned(),
            "Codex credential file is not valid JSON; delete it and log in again",
        ),
        (" ".repeat(1_048_577), "Codex credential file exceeds the 1 MiB limit"),
    ] {
        fs::write(&path, &source)?;
        let error = store.read().await.err().ok_or("accepted invalid login")?;
        assert_eq!(error.code, "INVALID_CREDENTIAL");
        assert_eq!(error.message, message);
        assert_eq!(store.commit(&CodexFile::default(), None).await, Err(error));
        assert_eq!(fs::read_to_string(&path)?, source);
        assert!(!path.with_extension("json.lock").exists());
    }
    Ok(())
}

#[test]
fn paths_are_selected_without_opening_a_store() -> Test {
    use ai_agent_sdk::login::LoginProvider;
    for provider in [LoginProvider::Codex, LoginProvider::Copilot, LoginProvider::Antigravity] {
        let id = provider.id();
        assert_eq!(
            provider.environment(),
            format!("AI_AGENT_SDK_{}_AUTH", id.to_ascii_uppercase())
        );
        assert_eq!(provider.select(None, None)?, format!(".providers/.{id}/auth.json"));
        assert_eq!(provider.select(Some(" \t"), Some("env.json"))?, "env.json");
        assert_eq!(
            provider.select(Some("explicit.json"), Some("env.json"))?,
            "explicit.json"
        );
        assert_eq!(
            provider.account_path("account-1")?,
            format!(".providers/.{id}/accounts/account-1.json")
        );
        let error = provider
            .account_path("bad..name")
            .err()
            .ok_or("invalid name accepted")?;
        assert!(
            error
                .message
                .starts_with("account name \"bad..name\" must be 1-64 letters, digits")
        );
    }
    Ok(())
}

#[derive(Deserialize)]
struct Rotation {
    id: String,
    text: String,
    record: Value,
}

async fn rotate<T: LoginDocument>(home: &Path, row: Rotation, mutate: impl FnOnce(&mut T) -> Test) -> Test {
    let path = home.join(format!("{}.json", row.id));
    let store = LoginFile::<T>::at(&path);
    let mut read = store.read().await?.ok_or("missing initial login")?;
    mutate(&mut read.value)?;
    let revision = store.commit(&read.value, Some(&read.revision)).await?;
    assert_eq!(
        Some(revision.as_str()),
        row.record.get("revision").and_then(Value::as_str)
    );
    assert_eq!(Some(&serde_json::to_value(read.value)?), row.record.get("value"));
    assert_eq!(fs::read_to_string(path)?, row.text);
    Ok(())
}

#[tokio::test]
async fn rust_rotations_are_readable_by_typescript() -> Test {
    let home = Home::create()?;
    for row in serde_json::from_str::<Vec<Row>>(include_str!("login_files.json"))? {
        fs::write(home.0.join(format!("{}.json", row.id)), row.text)?;
    }
    let rotations: Vec<Rotation> = serde_json::from_str(include_str!("login_rotations.json"))?;
    assert_eq!(rotations.len(), 3);
    for row in rotations {
        rotate_one(&home.0, row).await?;
    }
    Ok(())
}

async fn rotate_one(home: &Path, row: Rotation) -> Test {
    match row.id.as_str() {
        "codex" => {
            rotate::<CodexFile>(home, row, |file| {
                let tokens = file.tokens.value_mut().ok_or("missing tokens")?;
                tokens.refresh_token = "rotation-from-rust".into();
                Ok(())
            })
            .await?
        }
        "copilot" => {
            rotate::<CopilotFile>(home, row, |file| {
                file.github.token = "rotation-from-rust".into();
                Ok(())
            })
            .await?
        }
        "antigravity" => {
            rotate::<AntigravityFile>(home, row, |file| {
                file.tokens.refresh_token = "rotation-from-rust".into();
                Ok(())
            })
            .await?
        }
        _ => return Err("unknown login type".into()),
    }
    Ok(())
}
