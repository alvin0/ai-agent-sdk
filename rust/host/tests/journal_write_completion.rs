//! Force a real short write followed by EFBIG without limiting the test runner or filling a disk.
#![cfg(target_os = "linux")]

use ai_agent_sdk::{
    TokioHost,
    core::io::{AbortSignal, Host, HostError},
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

type Test = Result<(), Box<dyn std::error::Error>>;
const CHILD: &str = "SDK_JOURNAL_WRITE_CHILD";

fn limited(test: &str) -> Test {
    let dir = std::env::temp_dir().join(format!("sdk-write-{}-{test}", std::process::id()));
    fs::create_dir(&dir)?;
    let output = Command::new("/bin/sh")
        .args([
            "-c",
            "trap '' XFSZ && ulimit -f 1 && exec \"$1\" --exact \"$2\" --nocapture",
            "journal",
        ])
        .arg(std::env::current_exe()?)
        .arg(test)
        .env("HOME", &dir)
        .env(CHILD, &dir)
        .output();
    fs::remove_dir_all(&dir)?;
    let output = output?;
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    Ok(())
}

async fn call(host: &TokioHost, op: &str, input: Value) -> Result<Value, HostError> {
    host.call(&format!("journal.fs.{op}"), input, &AbortSignal::default())
        .await
}

async fn write(host: &TokioHost, path: &Path, offset: u64, line: &str) -> Result<Value, HostError> {
    call(host, "append", json!({"path":path,"offset":offset,"line":line})).await
}

#[tokio::test]
async fn append_rolls_back_before_returning() -> Test {
    let Some(dir) = std::env::var_os(CHILD) else {
        return limited("append_rolls_back_before_returning");
    };
    let path = Path::new(&dir).join("events");
    let host = TokioHost::new()?;
    call(&host, "openExclusive", json!([path, false])).await?;
    write(&host, &path, 0, "old\n").await?;
    let failed = write(&host, &path, 4, &"x".repeat(8192)).await;
    assert!(
        matches!(failed, Err(HostError::Callback(_))),
        "append returned {failed:?}"
    );
    assert_eq!(fs::metadata(&path)?.len(), 4);
    assert_eq!(fs::read(&path)?, b"old\n");
    write(&host, &path, 4, "new\n").await?;
    assert_eq!(fs::read(&path)?, b"old\nnew\n");
    Ok(())
}

#[tokio::test]
async fn cursor_write_reports_the_io_error() -> Test {
    let Some(dir) = std::env::var_os(CHILD) else {
        return limited("cursor_write_reports_the_io_error");
    };
    let path = Path::new(&dir).join("cursor");
    let host = TokioHost::new()?;
    call(&host, "openExclusive", json!([path, true])).await?;
    let failed = call(&host, "writeJson", json!([path, "x".repeat(8192)])).await;
    assert!(
        matches!(failed, Err(HostError::Callback(_))),
        "writeJson returned {failed:?}"
    );
    Ok(())
}
