#![cfg(all(unix, feature = "companion-sandbox"))]

use ai_agent_sdk::TokioHost;
use ai_agent_sdk_core::{
    io::{AbortController, HostError},
    sandbox::node::confined_open::{Action, run},
};
use serde_json::{Value, json};
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use tokio::{fs, io::AsyncWriteExt};

struct Files {
    subject: PathBuf,
    scenario: String,
    trace: RefCell<Vec<&'static str>>,
    file: tokio::sync::Mutex<Option<fs::File>>,
}

impl Files {
    async fn call(&self, name: &'static str) -> Result<Value, HostError> {
        match name {
            "captureParent" => self.trace.borrow_mut().push("realpath"),
            "assertWritable" => self.trace.borrow_mut().push("assertWritable"),
            "noFollow" => return Ok(json!(true)),
            "open" => return self.open().await,
            "sameParent" => {
                self.trace.borrow_mut().push("realpath");
                if self.scenario == "resolver-error" {
                    return Err(HostError::Callback(json!({ "handle": 1 })));
                }
                return Ok(json!(self.scenario != "changed-parent"));
            }
            "write" => {
                let mut file = self.file.lock().await;
                let file = file.as_mut().ok_or_else(|| HostError::Other("Missing file".into()))?;
                file.write_all(b"new").await.map_err(file_error)?;
                file.flush().await.map_err(file_error)?;
            }
            "close" | "discard" => {
                self.file.lock().await.take();
            }
            _ => return Err(HostError::Other(format!("Unexpected confined open effect {name}"))),
        }
        Ok(Value::Null)
    }

    async fn open(&self) -> Result<Value, HostError> {
        let append = self.scenario == "append";
        let opened = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(append)
            .truncate(!append)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.subject)
            .await;
        match opened {
            Ok(file) => {
                self.file.lock().await.replace(file);
                Ok(json!(true))
            }
            Err(error) if matches!(error.raw_os_error(), Some(libc::ELOOP | libc::EMLINK)) => Ok(json!(false)),
            Err(error) => Err(file_error(error)),
        }
    }
}

fn file_error(error: std::io::Error) -> HostError {
    HostError::Other(error.to_string())
}

#[tokio::test]
async fn replays_confined_file_acquisition() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("sdk-confined-parity-{}", std::process::id()));
    fs::create_dir(&path).await?;
    let result = replay(&path).await;
    fs::remove_dir_all(&path).await?;
    result
}

async fn replay(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/sandbox-node/open-write.json"
    ))?;
    for fixture in fixtures {
        replay_case(path, fixture).await?;
    }
    Ok(())
}

async fn replay_case(path: &std::path::Path, fixture: Value) -> Result<(), Box<dyn std::error::Error>> {
    let target = path.join("target");
    let scenario = fixture
        .get("scenario")
        .and_then(Value::as_str)
        .ok_or("missing scenario")?;
    let subject = path.join(scenario);
    fs::write(&target, "outside").await?;
    if scenario == "symlink" {
        fs::symlink(&target, &subject).await?;
    } else {
        fs::write(&subject, "old").await?;
    }
    let files = Rc::new(Files {
        subject,
        scenario: scenario.to_owned(),
        trace: RefCell::default(),
        file: tokio::sync::Mutex::default(),
    });
    let mut host = TokioHost::new()?;
    for effect in [
        "captureParent",
        "assertWritable",
        "noFollow",
        "open",
        "sameParent",
        "write",
        "close",
        "discard",
    ] {
        let files = Rc::clone(&files);
        host = host.with_callback(effect, async move |_, _| files.call(effect).await);
    }
    let action = if matches!(scenario, "append" | "truncate") {
        Action::Write
    } else {
        Action::Open
    };
    let error = match run(&host, &AbortController::new().signal(), action).await {
        Ok(()) => Value::Null,
        Err(HostError::Callback(fault)) if fault.get("confinedOpenDenied") == Some(&Value::Bool(true)) => {
            json!({ "name": "SandboxDeniedError", "code": "SANDBOX_DENIED", "original": false })
        }
        Err(HostError::Callback(fault)) if fault.get("handle") == Some(&json!(1)) => {
            json!({ "name": "Error", "code": null, "original": true })
        }
        Err(error) => return Err(error.into()),
    };
    let handle = files.file.lock().await.take();
    assert_eq!(handle.is_some(), scenario == "open");
    drop(handle);
    assert_eq!(
        json!({
            "scenario": scenario, "effects": files.trace.borrow().as_slice(), "error": error,
            "content": fs::read_to_string(&files.subject).await?,
        }),
        fixture
    );
    Ok(())
}
