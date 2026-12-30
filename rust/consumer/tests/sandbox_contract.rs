//! Deployment policy and grant consumption through the standalone sandbox surface.
use ai_agent_sdk::sandbox::{
    ApprovalScope, FileSystemAccess, FileSystemEntry, NetworkMode, ResourceLimits, ResourceUsage, SandboxApproval,
    SandboxApprovalGrant, SandboxError, SandboxExecutionPolicy, SandboxMode, SandboxPolicyDefaults,
    SandboxPolicyRequest, classify_exec, is_safe_bubblewrap_version, platform_chain,
};
use serde_json::{Value, json};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn recorded() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("sandbox_contract.json"))?)
}

fn deployment() -> SandboxPolicyDefaults {
    let mut defaults = SandboxPolicyDefaults::new("/work/./project", SandboxMode::WorkspaceWrite);
    defaults.network = Some(NetworkMode::Loopback);
    defaults.entries = vec![
        FileSystemEntry::new("/work/project/private", FileSystemAccess::Deny),
        FileSystemEntry::new("/tmp/staging", FileSystemAccess::Write),
    ];
    defaults
}

fn inspect(resolved: Result<SandboxExecutionPolicy, SandboxError>) -> Test<Value> {
    let policy = match resolved {
        Ok(p) => p,
        Err(e) => return Ok(json!({"error":e.to_string()})),
    };
    let Some(plan) = policy.grants()? else {
        return Ok(json!({"policy":policy}));
    };
    let paths = [
        "/work/project/src",
        "/work/project/.git/config",
        "/work/project/private",
        "/tmp/staging",
        "/other",
    ];
    let access = paths.map(|path| plan.access(path));
    Ok(
        json!({"policy":policy,"layers":plan.layers(),"access":access,"writable":plan.writable_roots(),
        "unreadable":plan.unreadable_paths()}),
    )
}

fn exercise(grant: SandboxApprovalGrant) -> Test<Value> {
    let defaults = deployment();
    let mut token = SandboxApproval::new(grant);
    let first = inspect(defaults.resolve(Default::default(), Some(&mut token), 100))?;
    let spent = token.spent();
    let next = inspect(defaults.resolve(Default::default(), Some(&mut token), 101))?;
    Ok(json!({"first":first,"spent":spent,"next":next}))
}

#[test]
fn grant_layers_and_restrictions_match_typescript() -> Test {
    let defaults = deployment();
    let mut narrow = SandboxPolicyRequest::default();
    narrow.mode = Some(SandboxMode::ReadOnly);
    narrow.network = Some(NetworkMode::Deny);
    narrow.session_id = Some("t".into());
    let mut widen = SandboxPolicyRequest::default();
    widen.mode = Some(SandboxMode::DangerFullAccess);
    let mut public = SandboxPolicyRequest::default();
    public.network = Some(NetworkMode::AllowAll);
    let mut relative = SandboxPolicyRequest::default();
    relative.cwd = Some("relative".to_owned());
    let restrict = |access| {
        let mut request = SandboxPolicyRequest::default();
        request.entries.push(FileSystemEntry::new("/work/project/src", access));
        request
    };
    let mut cases = Vec::new();
    let requests = [
        Default::default(),
        narrow,
        widen,
        public,
        relative,
        restrict(FileSystemAccess::Read),
        restrict(FileSystemAccess::Write),
    ];
    for request in requests {
        cases.push(inspect(defaults.resolve(request, None, 100))?);
    }
    assert_eq!(recorded()?.get("cases"), Some(&json!(cases)));
    Ok(())
}

#[test]
fn approval_scope_expiry_and_spending_match_typescript() -> Test {
    let mut once = SandboxApprovalGrant::default();
    once.mode = Some(SandboxMode::DangerFullAccess);
    once.network = Some(NetworkMode::AllowAll);
    let mut session = SandboxApprovalGrant::default();
    session.entries.push(FileSystemEntry::new(
        "/work/project/private/data",
        FileSystemAccess::Read,
    ));
    session.scope = ApprovalScope::Session;
    session.network = Some(NetworkMode::Deny);
    let mut expired = SandboxApprovalGrant::default();
    expired.expires_at = Some(1);
    expired.mode = Some(SandboxMode::WorkspaceWrite);
    let rows = [exercise(once)?, exercise(session)?, exercise(expired)?];
    assert_eq!(recorded()?.get("tokens"), Some(&json!(rows)));
    Ok(())
}

#[test]
fn runner_order_version_commands_and_breaches_match_typescript() -> Test {
    let expected = recorded()?;
    let chains = ["linux", "darwin", "win32", "other"].map(platform_chain);
    let versions = ["bubblewrap 0.11.9", "bubblewrap 0.12.0", "not a version"].map(is_safe_bubblewrap_version);
    assert_eq!(expected.get("chains"), Some(&json!(chains)));
    assert_eq!(expected.get("versions"), Some(&json!(versions)));
    let mut commands = Vec::new();
    for args in [
        ["pwd"].as_slice(),
        &["git", "status"],
        &["mkdir", "build"],
        &["fixture-tool", "arg"],
    ] {
        commands.push(classify_exec(args)?);
    }
    assert_eq!(expected.get("commands"), Some(&json!(commands)));
    let usage = ResourceUsage {
        wall_clock_ms: 8,
        peak_memory_bytes: 15,
        peak_processes: 2,
        cpu_ms: 4,
    };
    let limits = [
        ResourceLimits {
            wall_clock_ms: Some(2),
            processes: Some(1),
            ..Default::default()
        },
        ResourceLimits {
            memory_bytes: Some(12),
            ..Default::default()
        },
        ResourceLimits {
            cpu_ms: Some(6),
            ..Default::default()
        },
        ResourceLimits {
            processes: Some(1),
            ..Default::default()
        },
    ];
    let breaches = limits
        .map(|limit| limit.breached(&usage))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(expected.get("breaches"), Some(&json!(breaches)));
    Ok(())
}

mod login_home;
use ai_agent_sdk::{
    Cancel,
    sandbox::{ConfinedArgv, LocalSandbox, SandboxBackend, SandboxOutput},
};

struct Offline {
    version: &'static str,
    expected: String,
}

fn success(stdout: Vec<u8>) -> SandboxOutput {
    SandboxOutput {
        status: Some(0),
        stdout,
        stderr: Vec::new(),
        usage: ResourceUsage::default(),
    }
}

impl SandboxBackend for Offline {
    fn probe(&self, argv: ConfinedArgv) -> Result<SandboxOutput, SandboxError> {
        assert_eq!(argv.program, "bwrap");
        if argv.args == ["--version"] {
            return Ok(success(self.version.as_bytes().to_vec()));
        }
        assert_eq!(argv.args.last().map(String::as_str), Some("true"));
        assert!(argv.status_fd.is_some());
        Ok(success(Vec::new()))
    }
    async fn run(
        &self,
        argv: ConfinedArgv,
        limits: ResourceLimits,
        cancel: Cancel,
    ) -> Result<SandboxOutput, SandboxError> {
        assert_eq!(self.version, "bubblewrap 0.12.0");
        assert!(argv.args.iter().any(|arg| arg == "--unshare-net"));
        assert_eq!(argv.args.last().map(String::as_str), Some("pwd"));
        assert!(argv.args.iter().any(|arg| arg == &self.expected));
        assert!(argv.status_fd.is_some());
        assert_eq!(limits.wall_clock_ms, Some(500));
        assert!(cancel.reason().is_none());
        Ok(success(b"supervised".to_vec()))
    }
}

#[tokio::test]
async fn a_local_command_only_reaches_a_verified_supervisor() -> Test {
    let directory = login_home::Home::create()?;
    let expected = directory.0.canonicalize()?.to_string_lossy().into_owned();
    let mut defaults = SandboxPolicyDefaults::new(expected.clone(), SandboxMode::ReadOnly);
    defaults.network = Some(NetworkMode::Deny);
    for version in ["bubblewrap 0.11.9", "bubblewrap 0.12.0"] {
        let backend = Offline {
            version,
            expected: expected.clone(),
        };
        let runner = LocalSandbox::new("linux", backend);
        let policy = defaults.resolve(Default::default(), None, 1)?;
        let limits = ResourceLimits {
            wall_clock_ms: Some(500),
            ..Default::default()
        };
        let result = runner
            .run(policy, (vec!["pwd".to_owned()], limits), Cancel::new())
            .await;
        if version == "bubblewrap 0.11.9" {
            assert!(result.is_err());
        } else {
            assert_eq!(result?.stdout, b"supervised");
        }
    }
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn a_lossy_filename_cannot_stand_in_for_a_writable_entry() -> Test {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let directory = login_home::Home::create()?;
    let expected = directory
        .0
        .canonicalize()?
        .into_os_string()
        .into_string()
        .map_err(|_| "test root")?;
    std::fs::write(directory.0.join(OsString::from_vec(vec![0xff])), b"one")?;
    std::fs::write(directory.0.join("�"), b"two")?;
    let mut defaults = SandboxPolicyDefaults::new(expected.clone(), SandboxMode::WorkspaceWrite);
    defaults.network = Some(NetworkMode::Deny);
    let backend = Offline {
        version: "bubblewrap 0.12.0",
        expected,
    };
    let runner = LocalSandbox::new("linux", backend);
    let policy = defaults.resolve(Default::default(), None, 1)?;
    let limits = ResourceLimits {
        wall_clock_ms: Some(500),
        ..Default::default()
    };
    let result = runner
        .run(policy, (vec!["pwd".to_owned()], limits), Cancel::new())
        .await;
    assert!(matches!(result,Err(SandboxError(message)) if message=="Incomplete sandbox alias scan"));
    Ok(())
}
