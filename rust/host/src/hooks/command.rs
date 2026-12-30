//! Process IO. Capture and interpret a result only when the child and both pipes have settled.
use super::{HookDiagnostic, Options, Payload, Shell, TransportKind};
use crate::{
    Error, HookInput, HookOutput,
    core::node::hooks::native::{Capture, Invocation},
};
use std::{
    io,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
};

/// A command hook. Executes directly with no arguments unless a shell is selected explicitly.
#[derive(Clone)]
pub struct CommandHook {
    command: String,
    arguments: Vec<String>,
    shell: Option<Shell>,
    options: Options,
}

impl CommandHook {
    /// Launch a trusted executable by name or absolute path. No implicit shell.
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            arguments: Vec::new(),
            shell: None,
            options: Options::default(),
        }
    }

    /// Select direct invocation with an explicit list of arguments, replacing any shell choice.
    pub fn args(mut self, values: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.arguments = values.into_iter().map(Into::into).collect();
        self.shell = None;
        self
    }

    /// Interpret the command string with this shell. Replaces direct arguments.
    pub fn shell(mut self, shell: Shell) -> Self {
        self.arguments.clear();
        self.shell = Some(shell);
        self
    }

    /// Send one event and wait for the command to finish.
    pub async fn run(&self, input: HookInput) -> Result<HookOutput, Error> {
        self.options
            .wait(TransportKind::Command, &input, |limit| self.execute(&input, limit))
            .await
    }

    async fn execute(&self, input: &HookInput, limit: u64) -> Result<HookOutput, Error> {
        let spec = Invocation::new(&self.command, &self.arguments, self.shell, cfg!(windows))?;
        let cwd = self.options.cwd()?;
        let payload = Payload::new(input, &cwd.to_string_lossy());
        let result = spawn(spec, &cwd, payload.text.as_bytes(), limit)
            .await
            .map_err(|_| TransportKind::Command.failed())?;
        payload.completed(result, limit, |issue| self.options.report(issue))
    }
    /// Use an explicit working directory. Defaults to the process working directory.
    pub fn project_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.options.project = Some(path.into());
        self
    }

    /// Cap each output stream in bytes. Defaults to one MiB.
    pub fn max_output_bytes(mut self, bytes: u64) -> Self {
        self.options.bounds.bytes = Some(bytes);
        self
    }

    /// Set the hook's own deadline. Defaults to 60 seconds.
    pub fn timeout(mut self, time: Duration) -> Self {
        self.options.bounds.timeout = Some(time);
        self
    }

    /// Receive output diagnostics. They are ignored by default.
    pub fn on_diagnostic(mut self, report: impl Fn(HookDiagnostic) + Send + Sync + 'static) -> Self {
        self.options.diagnostic = Some(Arc::new(report));
        self
    }
}

fn program(spec: Invocation) -> Command {
    if spec.shell {
        let (shell, switch) = if cfg!(windows) {
            ("cmd.exe", "/C")
        } else {
            ("/bin/sh", "-c")
        };
        let mut command = Command::new(shell);
        command.arg(switch).arg(spec.command);
        command
    } else {
        let mut command = Command::new(spec.command);
        command.args(spec.args);
        command
    }
}

async fn drain(mut stream: impl AsyncRead + Unpin, limit: u64) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    (&mut stream)
        .take(limit.saturating_add(1))
        .read_to_end(&mut head)
        .await?;
    tokio::io::copy(&mut stream, &mut tokio::io::sink()).await?;
    Ok(head)
}

struct Group(Option<u32>);

impl Drop for Group {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            let mut process = if cfg!(unix) {
                let mut kill = std::process::Command::new("/bin/kill");
                kill.args(["-KILL", "--", &format!("-{id}")]);
                kill
            } else {
                let mut kill = std::process::Command::new("taskkill.exe");
                kill.args(["/pid", &id.to_string(), "/t", "/f"]);
                kill
            };
            let _ = process.stderr(Stdio::null()).stdout(Stdio::null()).status();
        }
    }
}

async fn spawn(spec: Invocation, cwd: &Path, body: &[u8], limit: u64) -> io::Result<Capture> {
    let mut program = program(spec);
    program
        .current_dir(cwd)
        .env("HOOK_PROJECT_DIR", cwd)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    program.process_group(0);
    let mut child = program.spawn()?;
    let mut group = Group(child.id());
    let missing = || io::Error::other("missing hook pipe");
    let mut stdin = child.stdin.take().ok_or_else(missing)?;
    let stdout = child.stdout.take().ok_or_else(missing)?;
    let stderr = child.stderr.take().ok_or_else(missing)?;
    let write = async move {
        match stdin.write_all(body).await {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            result => result,
        }
    };
    let ((), stdout, stderr, status) =
        tokio::try_join!(write, drain(stdout, limit), drain(stderr, limit), child.wait())?;
    group.0 = None;
    Ok(Capture {
        code: status.code(),
        signal: None,
        stdout,
        stderr,
    })
}
