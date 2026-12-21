#![cfg(feature = "companion-sandbox")]

use ai_agent_sdk_core::sandbox::node::runner::{Exit, Probe, probe};
use serde::Deserialize;
use std::convert::Infallible;

#[derive(Deserialize)]
struct Fixture {
    runner: String,
    replies: Vec<Reply>,
    accepted: bool,
    calls: Vec<Call>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    Failed(String),
    Exit {
        status: i32,
        #[serde(default)]
        stdout: String,
        #[serde(default)]
        stderr: String,
    },
}

#[derive(Deserialize)]
struct Call {
    args: Vec<String>,
}

#[test]
fn replays_the_portable_runner_probe() -> Result<(), Box<dyn std::error::Error>> {
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/sandbox-node/runner-probe.json"
    ))?;
    for fixture in fixtures {
        let mut replies = fixture.replies.into_iter();
        let mut probes = Vec::new();
        let accepted = probe(&fixture.runner, |operation| {
            probes.push(operation);
            Ok::<_, Infallible>(match replies.next() {
                Some(Reply::Exit { status, stdout, stderr }) => Exit {
                    success: status == 0,
                    stdout,
                    stderr,
                },
                Some(Reply::Failed(mode)) => {
                    assert_eq!(mode, "throws");
                    Exit {
                        success: false,
                        stdout: String::new(),
                        stderr: String::new(),
                    }
                }
                None => Exit {
                    success: false,
                    stdout: String::new(),
                    stderr: String::new(),
                },
            })
        })?;
        assert_eq!(accepted, fixture.accepted);
        assert_eq!(probes.len(), fixture.calls.len());
        for (operation, call) in probes.into_iter().zip(fixture.calls) {
            let expected = if call.args.iter().any(|arg| arg == "--version") {
                Probe::Version
            } else if fixture.runner == "seatbelt" {
                Probe::Seatbelt
            } else {
                Probe::Bubblewrap {
                    restricted: fixture.runner == "bwrap-restricted",
                }
            };
            assert!(operation == expected);
        }
    }
    Ok(())
}
