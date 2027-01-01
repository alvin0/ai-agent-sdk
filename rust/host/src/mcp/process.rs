//! A subprocess-backed MCP transport with one outstanding request.
use super::{Client, ClientOptions, Incoming, McpError, Rpc, Transport};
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
    input: tokio::sync::mpsc::Sender<WriteLine>,
    output: tokio::sync::mpsc::Receiver<Result<Value, McpError>>,
}

struct WriteLine {
    line: Line,
    result: tokio::sync::oneshot::Sender<()>,
}

impl Pipes {
    fn open(child: &mut Child, limit: u32) -> Result<Self, McpError> {
        let failure = || McpError::new("Could not open the MCP process pipes");
        let stdin = child.stdin.take().ok_or_else(failure)?;
        let stdout = child.stdout.take().ok_or_else(failure)?;
        let (input, writes) = tokio::sync::mpsc::channel::<WriteLine>(1);
        let (replies, output) = tokio::sync::mpsc::channel(1);
        std::thread::Builder::new()
            .spawn(move || writer(stdin, writes))
            .map_err(|_| failure())?;
        std::thread::Builder::new()
            .spawn(move || reader(stdout, replies, limit))
            .map_err(|_| failure())?;
        Ok(Self { input, output })
    }

    async fn write(&self, rpc: &Rpc) -> Result<(), McpError> {
        let failed = || McpError::new("Could not write to the MCP process");
        let (result, ack) = tokio::sync::oneshot::channel();
        self.input
            .send(WriteLine {
                line: Line::frame(rpc)?,
                result,
            })
            .await
            .map_err(|_| failed())?;
        ack.await.map_err(|_| failed())
    }

    async fn send(&mut self, rpc: Rpc) -> Result<Option<Value>, McpError> {
        self.write(&rpc).await?;
        if rpc.message.get("id").is_none() {
            return Ok(None);
        }
        while let Some(message) = self.output.recv().await {
            match rpc.incoming(message?) {
                Incoming::Matched(value) => return Ok(Some(value)),
                Incoming::Answer(reply) => self.write(&reply).await?,
                Incoming::Ignore => (),
            }
        }
        Err(McpError::new("MCP process closed the response stream"))
    }
}

fn writer(mut stdin: ChildStdin, mut writes: tokio::sync::mpsc::Receiver<WriteLine>) {
    while let Some(write) = writes.blocking_recv() {
        if stdin.write_all(&write.line.bytes).and_then(|()| stdin.flush()).is_err() {
            break;
        }
        let _received = write.result.send(());
    }
}

fn reader(stdout: ChildStdout, replies: tokio::sync::mpsc::Sender<Result<Value, McpError>>, limit: u32) {
    let mut reader = BufReader::new(stdout);
    let mut buffer = Vec::new();
    loop {
        let message = read_line(&mut reader, &mut buffer, limit);
        let failed = message.is_err();
        if replies.blocking_send(message).is_err() || failed {
            break;
        }
    }
}

fn read_line(reader: &mut BufReader<ChildStdout>, buffer: &mut Vec<u8>, limit: u32) -> Result<Value, McpError> {
    loop {
        buffer.clear();
        reader
            .by_ref()
            .take(u64::from(limit) + 1)
            .read_until(b'\n', buffer)
            .map_err(|_| McpError::new("Could not read from the MCP process"))?;
        if let Some(message) = Line::decode(buffer, limit)? {
            return Ok(message);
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
        process.pipes = Some(Pipes::open(&mut process.child, settings.max_buffer_size)?);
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

impl Transport for Process {
    fn discovery_probe(&self) -> bool {
        false
    }

    async fn exchange(&mut self, rpc: Rpc) -> Result<Option<Value>, McpError> {
        self.pipes
            .as_mut()
            .ok_or_else(|| McpError::new("MCP process closed"))?
            .send(rpc)
            .await
    }

    async fn cancel(&mut self, rpc: Rpc) {
        if let Some(pipes) = &self.pipes
            && let Ok(line) = Line::encode(rpc)
        {
            let (result, _ack) = tokio::sync::oneshot::channel();
            let _sent = pipes.input.try_send(WriteLine { line, result });
        }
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
/// RPC messages must nest fewer than 128 arrays and objects. A deeper reply
/// produces an MCP recursion limit error, available as the source during startup.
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
