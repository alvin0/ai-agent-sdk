//! Recorded environment, process timing, and end-to-end supervisor over a local runner.
use ai_agent_sdk::sandbox::{ConfinedEnvironment, ResourceUsage, SandboxMode, parse_cpu_time, sandbox_child_started};
use serde_json::{Value, json};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("sandbox_supervisor.json"))?)
}
fn environment() -> Test<ConfinedEnvironment> {
    let source = fixture()?.get("env").ok_or("no env")?.clone();
    let source: std::collections::BTreeMap<String, String> = serde_json::from_value(source)?;
    Ok(ConfinedEnvironment::new(source))
}

#[test]
fn scrubbed_names_markers_status_and_clock_match_typescript() -> Test {
    let f = fixture()?;
    let env = environment()?;
    assert_eq!(f.get("baseline"), Some(&json!(env.filtered())));
    let allow = serde_json::from_value::<Vec<String>>(f.get("allow").ok_or("no allow")?.clone())?;
    let values = env.clone().allow(allow).for_runner("bwrap", SandboxMode::ReadOnly);
    assert_eq!(f.pointer("/spawn/env"), Some(&json!(values)));
    let all = env.inherit(true).for_runner("bwrap", SandboxMode::ReadOnly);
    assert_eq!(f.get("inherited"), Some(&json!(all)));
    for row in f.get("frames").and_then(Value::as_array).ok_or("no frames")? {
        let text = row.get(0).and_then(Value::as_str).ok_or("no frame")?;
        assert_eq!(row.get(1), Some(&json!(sandbox_child_started(text))));
    }
    for row in f.get("clocks").and_then(Value::as_array).ok_or("no clocks")? {
        let text = row.get(0).and_then(Value::as_str).ok_or("no time")?;
        assert_eq!(row.get(1), Some(&json!(parse_cpu_time(text))));
    }
    Ok(())
}

#[test]
fn resource_samples_track_the_runner_tree_and_preserve_peaks() -> Test {
    let mut usage = ResourceUsage::default();
    let table = "77 1 77 100 00:03\n78 77 78 20 00:02\n111 1 111 333 01:03";
    usage.record(table, 77, 250)?;
    usage.record("77 1 77 15 00:04", 77, 500)?;
    assert_eq!(usage.peak_processes, 2);
    assert_eq!(usage.peak_memory_bytes, 120 * 1024);
    assert_eq!(usage.cpu_ms, 5000);
    assert_eq!(usage.wall_clock_ms, 500);
    Ok(())
}

#[cfg(target_os = "linux")]
mod login_home;

#[cfg(target_os = "linux")]
mod process {
    use super::{Test, login_home::Home};
    use ai_agent_sdk::{
        Cancel,
        sandbox::{
            ConfinedEnvironment, LocalSandbox, ProcessSupervisor, ResourceBreach, ResourceLimits,
            SandboxExecutionPolicy, SandboxMode, SandboxPolicyDefaults, is_safe_bubblewrap_version,
        },
    };
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process::Command,
        time::Duration,
    };
    use tokio::time::{sleep, timeout};

    // A concurrent fork can inherit an open writer until exec. Keep runner installation
    // and all process creation in this test binary mutually exclusive.
    static PROCESSES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    const RUNNER: &str = r#"#!/bin/sh
set -eu
test -z "${SDK_TEST_TOKEN-}"
test -z "${UNLISTED-}"
test "$AI_AGENT_SDK_SANDBOX" = bwrap
test "$AI_AGENT_SDK_SANDBOX_MODE" = read-only
if test "$1" = --version; then echo 'bubblewrap 0.12.0'; exit 0; fi
test -e /proc/self/fd/3
while test "$1" != --;do shift;done
shift
echo '{"child-pid":1}' >&3
exec 3>&-
exec "$@"
"#;

    fn sandbox(dir: &Path, real: bool) -> Test<(LocalSandbox<ProcessSupervisor>, SandboxExecutionPolicy)> {
        let supervisor = if real {
            ProcessSupervisor::default()
        } else {
            let program = dir.join("fake bwrap");
            fs::write(&program, RUNNER)?;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
            ProcessSupervisor::with_bubblewrap(program)?
        };
        let root = dir.to_str().ok_or("home")?;
        let env = ConfinedEnvironment::new([
            ("PATH", "/usr/bin:/bin"),
            ("HOME", root),
            ("SDK_TEST_TOKEN", "invented"),
            ("VISIBLE", "ok"),
            ("UNLISTED", "no"),
        ])
        .allow(["SDK_TEST_TOKEN", "VISIBLE"]);
        let service = LocalSandbox::new("linux", supervisor).environment(env);
        let defaults = SandboxPolicyDefaults::new(root, SandboxMode::ReadOnly);
        Ok((service, defaults.resolve(Default::default(), None, 1)?))
    }

    fn installed(dir: &Path) -> bool {
        Command::new("/usr/bin/bwrap")
            .arg("--version")
            .env_clear()
            .env("HOME", dir)
            .output()
            .is_ok_and(|reply| {
                reply.status.success() && is_safe_bubblewrap_version(&String::from_utf8_lossy(&reply.stdout))
            })
    }

    #[tokio::test]
    async fn inherited_secret_is_removed_from_both_probes_and_commands() -> Test {
        let _guard = PROCESSES.lock().await;
        const CHILD: &str = "SDK_FIXTURE_ENVIRONMENT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let home = Home::create()?;
            let result = Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "process::inherited_secret_is_removed_from_both_probes_and_commands",
                ])
                .env_clear()
                .env("HOME", &home.0)
                .env("TMPDIR", &home.0)
                .env("PATH", "/usr/bin:/bin")
                .env(CHILD, "test")
                .env("SDK_TEST_TOKEN", "synthetic")
                .output()?;
            assert!(result.status.success());
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return Ok(());
        }
        assert_eq!(std::env::var("SDK_TEST_TOKEN")?, "synthetic");
        let home = Home::create()?;
        let (_, policy) = sandbox(&home.0, false)?;
        let supervisor = ProcessSupervisor::with_bubblewrap(home.0.join("fake bwrap"))?;
        let runner = LocalSandbox::new("linux", supervisor);
        let argv = ["/bin/sh", "-c", r#"test -z "${SDK_TEST_TOKEN-}""#]
            .map(str::to_owned)
            .to_vec();
        let result = runner
            .run(policy, (argv, ResourceLimits::default()), Cancel::new())
            .await?;
        assert_eq!(result.status, Some(0));
        Ok(())
    }

    #[tokio::test]
    async fn refuses_missing_or_outdated_bubblewrap_before_any_command() -> Test {
        let _guard = PROCESSES.lock().await;
        let dir = Home::create()?;
        if !installed(&dir.0) {
            let (service, policy) = sandbox(&dir.0, true)?;
            let result = service
                .run(
                    policy,
                    (vec!["true".to_owned()], ResourceLimits::default()),
                    Cancel::new(),
                )
                .await;
            assert!(result.is_err());
        }
        Ok(())
    }

    #[tokio::test]
    async fn sends_argv_verbatim_and_closes_the_status_pipe_in_the_guest() -> Test {
        let _guard = PROCESSES.lock().await;
        let dir = Home::create()?;
        let real = installed(&dir.0);
        let (runner, policy) = sandbox(&dir.0, real)?;
        let arg = "the 'quotes' \"stay\" $(false)\nand so does the newline";
        let body = r#"test -z "${SDK_TEST_TOKEN-}" && test -z "${UNLISTED-}" && test "$VISIBLE" = ok || exit 9
test ! -e /proc/self/fd/3 || exit 10
if read -r line; then exit 11; fi
printf '%s' "$1"
"#;
        let argv = ["/bin/sh", "-c", body, "guest", arg].map(str::to_owned).to_vec();
        let out = runner
            .run(policy, (argv, ResourceLimits::default()), Cancel::new())
            .await?;
        assert_eq!(out.status, Some(0));
        assert_eq!(out.stdout, arg.as_bytes());
        assert!(out.stderr.is_empty());
        Ok(())
    }

    async fn started(path: &Path) -> Test<Vec<u32>> {
        loop {
            if let Ok(ids) = fs::read_to_string(path)
                && ids.split_whitespace().count() == 2
            {
                return Ok(ids.split_whitespace().map(str::parse).collect::<Result<_, _>>()?);
            }
            sleep(Duration::from_millis(5)).await;
        }
    }

    fn stopped(id: u32) -> bool {
        let path = PathBuf::from(format!("/proc/{id}/stat"));
        match fs::read_to_string(&path) {
            Ok(row) => row.contains(") Z ") || row.contains(") X "),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    }

    async fn stop_group(limited: bool) -> Test {
        let home = Home::create()?;
        stop_job(&home.0, sandbox(&home.0, false)?, limited).await
    }

    async fn stop_job(
        dir: &Path,
        (runner, policy): (LocalSandbox<ProcessSupervisor>, SandboxExecutionPolicy),
        limited: bool,
    ) -> Test {
        let file = dir.join("ids");
        let body = r#"sleep 30 & echo "$$ $!" >"$HOME/ids"; wait"#;
        let argv = ["/bin/sh", "-c", body].map(str::to_owned).to_vec();
        let limits = ResourceLimits {
            wall_clock_ms: limited.then_some(1000),
            ..Default::default()
        };
        let cancel = Cancel::new();
        let input = cancel.clone();
        let mut job = tokio::spawn(async move { runner.run(policy, (argv, limits), input).await });
        let ids = tokio::select! {
            biased;
            ready = started(&file) => ready?,
            ended = &mut job => {
                let output = ended??;
                return Err(format!(
                    "guest exited before reporting process ids (status {:?}, stdout {:?}, stderr {:?})",
                    output.status,
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr),
                ).into());
            }
        };
        if !limited {
            cancel.cancel("test canceled");
        }
        let result = job.await?;
        if limited {
            assert!(matches!(
                limits.breached(&result?.usage)?,
                Some(ResourceBreach::WallClock)
            ));
        } else {
            assert_eq!(result.err().ok_or("expected cancellation")?.0, "test canceled");
        }
        while !ids.iter().all(|&id| stopped(id)) {
            sleep(Duration::from_millis(5)).await;
        }
        Ok(())
    }

    #[tokio::test]
    async fn reports_probe_error_when_a_sibling_holds_the_executable_open_for_writing() -> Test {
        let _guard = PROCESSES.lock().await;
        let home = Home::create()?;
        let service = sandbox(&home.0, false)?;
        let runner = home.0.join("fake bwrap");
        let writer = fs::OpenOptions::new().write(true).open(&runner)?;
        // Only the sibling retains the write descriptor. Its stdin stays open until wait().
        let mut sibling = Command::new("/bin/cat")
            .stdin(std::process::Stdio::piped())
            .stdout(writer)
            .spawn()?;
        let probe = Command::new(runner).env_clear().arg("--version").output();
        let result = timeout(Duration::from_secs(6), stop_job(&home.0, service, false)).await;
        assert!(sibling.wait()?.success());
        let message = result?.err().ok_or("ran an executable open for writing")?.to_string();
        let busy = probe.err().ok_or("direct probe unexpectedly succeeded")?;
        assert_eq!(busy.kind(), std::io::ErrorKind::ExecutableFileBusy);
        assert_eq!(message, format!("Sandbox supervisor: {busy}"));
        Ok(())
    }

    #[tokio::test]
    async fn cancel_and_wall_deadline_reap_the_entire_process_group() -> Test {
        let _guard = PROCESSES.lock().await;
        for limited in [false, true] {
            timeout(Duration::from_secs(6), stop_group(limited)).await??;
        }
        Ok(())
    }
}

#[test]
fn iterable_allow_list_preserves_only_the_selected_names() -> Test {
    let expected: Value = serde_json::from_str(include_str!("sandbox_nullish.json"))?;
    let source = [("PATH", "/bin"), ("TAG", "one"), ("HIDDEN", "two")];
    let names = std::collections::BTreeSet::from(["TAG"]);
    let env = ConfinedEnvironment::new(source).allow(names);
    assert_eq!(expected.get("env"), Some(&json!(env.filtered())));
    Ok(())
}
