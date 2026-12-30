//! A subprocess-backed MCP transport with one outstanding request.
use super::{Client, ClientOptions, McpError, Rpc, Transport};
pub use crate::core::mcp::client::stdio::StdioStartupError;
use crate::core::mcp::client::stdio::{BUFFER_BYTES, Line, Program};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::Duration,
};
use tokio::time::{Instant, sleep};

/// Command and I/O settings. The executable runs directly, without a shell.
pub struct StdioOptions {
    program: Program,
    /// Arguments in order, empty by default.
    pub args: Vec<String>,
    /// Environment overrides on top of the MCP portable environment.
    pub env: BTreeMap<String, String>,
    /// Working directory, inherited by default.
    pub cwd: Option<PathBuf>,
    /// Maximum reply line length, including delimiters. Defaults to 10 MiB.
    pub max_buffer_size: u32,
    /// Inherit the parent stderr by default. Disable to discard it.
    pub inherit_stderr: bool,
    /// Grace after closing stdin before forced termination. Defaults to two seconds.
    pub close_grace: Duration,
}

impl StdioOptions {
    /// Validate the command without starting a process.
    pub fn new(command: impl Into<String>) -> Result<Self, McpError> {
        Ok(Self {
            program: Program::new(command.into())?,
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
            max_buffer_size: BUFFER_BYTES,
            inherit_stderr: true,
            close_grace: Duration::from_secs(2),
        })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.program.command());
        command.args(&self.args).env_clear();
        if let Some(cwd) = &self.cwd {
            command.current_dir(cwd);
        }
        for name in INHERIT {
            if let Ok(value) = std::env::var(name)
                && !value.starts_with("()")
            {
                command.env(name, value);
            }
        }
        command.envs(&self.env).stdin(Stdio::piped()).stdout(Stdio::piped());
        if !self.inherit_stderr {
            command.stderr(Stdio::null());
        }
        command
    }
}

// Only inherit the process variables exposed by the MCP stdio transport.
#[cfg(not(windows))]
const INHERIT: &[&str] = &["HOME", "LOGNAME", "PATH", "SHELL", "TERM", "USER"];
#[cfg(windows)]
const INHERIT: &[&str] = &[
    "APPDATA",
    "COMSPEC",
    "HOMEDRIVE",
    "HOMEPATH",
    "LOCALAPPDATA",
    "PATH",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "USERNAME",
    "USERPROFILE",
    "WINDIR",
];

/// A supervised MCP child. Closing sends EOF. Dropping a live client terminates and reaps it.
pub struct Process {
    child: Child,
    pipes: Option<Pipes>,
    grace: Duration,
}

struct Pipes {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    limit: u32,
}

impl Pipes {
    fn send(&mut self, line: Line) -> Result<Option<Value>, McpError> {
        let failed = |_| McpError::new("Could not write to the MCP process");
        self.input.write_all(&line.bytes).map_err(failed)?;
        self.input.flush().map_err(failed)?;
        if !line.expects_reply {
            return Ok(None);
        }
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            self.output
                .by_ref()
                .take(u64::from(self.limit) + 1)
                .read_until(b'\n', &mut buffer)
                .map_err(|_| McpError::new("Could not read from the MCP process"))?;
            if let Some(message) = Line::decode(&buffer, self.limit)? {
                return Ok(Some(message));
            }
        }
    }
}

impl Process {
    fn spawn(settings: StdioOptions) -> Result<Self, McpError> {
        let failure = || McpError::new("Could not start the MCP process");
        let child = settings.command().spawn().map_err(|_| failure())?;
        let mut process = Self {
            child,
            pipes: None,
            grace: settings.close_grace,
        };
        process.pipes = Some(Pipes {
            input: process.child.stdin.take().ok_or_else(failure)?,
            output: BufReader::new(process.child.stdout.take().ok_or_else(failure)?),
            limit: settings.max_buffer_size,
        });
        Ok(process)
    }
}

fn terminate(child: &mut Child) {
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _killed = child.kill();
        let _reaped = child.wait();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        terminate(&mut self.child);
    }
}

// A cancelled read cannot be reused by a later RPC. Termination wakes the I/O worker.
struct InFlight<'a>(Option<&'a mut Child>);
impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if let Some(child) = self.0.take() {
            terminate(child);
        }
    }
}

impl Transport for Process {
    fn discovery_probe(&self) -> bool {
        false
    }

    async fn exchange(&mut self, rpc: Rpc) -> Result<Option<Value>, McpError> {
        let line = Line::encode(rpc)?;
        let mut pipes = self.pipes.take().ok_or_else(|| McpError::new("MCP process closed"))?;
        let mut guard = InFlight(Some(&mut self.child));
        let (pipes, message) = tokio::task::spawn_blocking(move || {
            let message = pipes.send(line)?;
            Ok::<_, McpError>((pipes, message))
        })
        .await
        .map_err(|_| McpError::new("MCP process worker stopped"))??;
        self.pipes = Some(pipes);
        guard.0 = None;
        Ok(message)
    }

    async fn close(&mut self) -> Result<(), McpError> {
        self.pipes = None;
        let start = Instant::now();
        while start.elapsed() < self.grace {
            if self
                .child
                .try_wait()
                .map_err(|_| McpError::new("MCP process wait failed"))?
                .is_some()
            {
                return Ok(());
            }
            sleep(Duration::from_millis(5)).await;
        }
        terminate(&mut self.child);
        Ok(())
    }
}

/// A client with an owned subprocess transport.
pub type StdioClient = Client<Process>;

/// Spawn, negotiate and publish the initial catalog. Dropping the connection
/// attempt terminates the child. Operation deadlines are opt-in via Tokio timeout.
pub async fn connect_stdio(
    options: ClientOptions,
    settings: StdioOptions,
) -> Result<StdioClient, Box<StdioStartupError>> {
    let failed = |cause| Box::new(StdioStartupError::from_cause(cause, false));
    let process = tokio::task::spawn_blocking(move || Process::spawn(settings))
        .await
        .map_err(|_| failed(McpError::new("MCP process worker stopped")))?
        .map_err(failed)?;
    Client::connect(options, process)
        .await
        .map_err(|cause| Box::new(StdioStartupError::from_cause(cause, true)))
}
