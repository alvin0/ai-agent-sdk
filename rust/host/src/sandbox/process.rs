//! Local supervision. Only the runner can write its status channel.
use super::{
    Cancel, ConfinedArgv, ResourceLimits, ResourceUsage, SandboxBackend, SandboxError, SandboxOutput, sample_interval,
    sandbox_child_started,
};
use rustix::process::{Pid, Signal, kill_process_group};
use std::{
    io::{self, Read},
    os::{
        fd::OwnedFd,
        unix::{net::UnixStream, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, SandboxError>;

/// Built-in Unix supervisor. The default bubblewrap is /usr/bin/bwrap. The macOS
/// runner is /usr/bin/sandbox-exec. Output is bounded to 8 MiB per stream.
/// Resource limits are sampled, so short-lived spikes can escape detection.
pub struct ProcessSupervisor {
    bubblewrap: PathBuf,
}

impl Default for ProcessSupervisor {
    fn default() -> Self {
        Self {
            bubblewrap: PathBuf::from("/usr/bin/bwrap"),
        }
    }
}

impl ProcessSupervisor {
    /// Select a trusted bubblewrap executable by absolute path. Never select it
    /// from user input or a command's environment. All capability checks still run.
    pub fn with_bubblewrap(program: impl Into<PathBuf>) -> Result<Self> {
        let bubblewrap = program.into();
        if !bubblewrap.is_absolute() {
            return Err(SandboxError("Expected an absolute bubblewrap path".into()));
        }
        Ok(Self { bubblewrap })
    }
}

struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

struct Control {
    signal: Cancel,
    stopped: Arc<AtomicBool>,
    limits: ResourceLimits,
}

impl Control {
    fn check(&self) -> Result<()> {
        if let Some(reason) = self.signal.reason() {
            return Err(SandboxError(reason.to_string()));
        }
        if self.stopped.load(Ordering::Acquire) {
            return Err(SandboxError("Sandbox operation dropped".into()));
        }
        Ok(())
    }
}

impl SandboxBackend for ProcessSupervisor {
    fn probe(&self, argv: ConfinedArgv) -> Result<SandboxOutput> {
        let limits = ResourceLimits {
            wall_clock_ms: Some(5000),
            ..Default::default()
        };
        let control = Control {
            limits,
            signal: Cancel::new(),
            stopped: Arc::default(),
        };
        supervise(&self.bubblewrap, argv, control)
    }

    async fn run(&self, argv: ConfinedArgv, limits: ResourceLimits, cancel: Cancel) -> Result<SandboxOutput> {
        let runner = self.bubblewrap.clone();
        let stop = Stop(Arc::default());
        let control = Control {
            limits,
            signal: cancel,
            stopped: stop.0.clone(),
        };
        tokio::task::spawn_blocking(move || supervise(&runner, argv, control))
            .await
            .map_err(|_| SandboxError("Sandbox supervisor stopped".into()))?
    }
}

fn io_error(e: io::Error) -> SandboxError {
    SandboxError(format!("Sandbox supervisor: {e}"))
}

struct Channel {
    reader: UnixStream,
    bytes: Vec<u8>,
}
impl Channel {
    fn open() -> Result<(Self, Stdio)> {
        let (reader, writer) = UnixStream::pair().map_err(io_error)?;
        reader.set_nonblocking(true).map_err(io_error)?;
        let output = Stdio::from(OwnedFd::from(writer));
        Ok((
            Self {
                reader,
                bytes: Vec::new(),
            },
            output,
        ))
    }

    fn drain(&mut self, max: usize) -> Result<()> {
        let mut buffer = [0; 16384];
        loop {
            let n = match self.reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(io_error(error)),
            };
            let bytes = buffer
                .get(..n)
                .filter(|_| self.bytes.len().saturating_add(n) <= max)
                .ok_or_else(|| SandboxError("Sandbox output limit exceeded".into()))?;
            self.bytes.extend_from_slice(bytes);
        }
        Ok(())
    }
}

struct Process {
    child: Child,
    stdout: Channel,
    stderr: Channel,
    status: Option<Channel>,
    reaped: bool,
}

impl Drop for Process {
    fn drop(&mut self) {
        if !self.reaped {
            self.stop();
            let _waited = self.child.wait();
        }
    }
}

impl Process {
    fn start(path: &Path, argv: ConfinedArgv) -> Result<Self> {
        let (stdout, out) = Channel::open()?;
        let (stderr, err) = Channel::open()?;
        let program = if argv.program == "bwrap" {
            path
        } else {
            Path::new(argv.program)
        };
        let (mut command, status) = match argv.status_fd {
            None => (Command::new(program), None),
            Some(3) => {
                let (status, writer) = Channel::open()?;
                // Redirections are fixed. All program arguments stay positional.
                let mut shell = Command::new("/bin/sh");
                shell
                    .args(["-c", r#"exec 3>&0 </dev/null "$@""#, "sh"])
                    .arg(program)
                    .stdin(writer);
                (shell, Some(status))
            }
            Some(_) => return Err(SandboxError("Unexpected sandbox status descriptor".into())),
        };
        if status.is_none() {
            command.stdin(Stdio::null());
        }
        let child = command
            .process_group(0)
            .env_clear()
            .envs(argv.env)
            .args(argv.args)
            .stdout(out)
            .stderr(err)
            .spawn()
            .map_err(io_error)?;
        Ok(Self {
            child,
            stdout,
            stderr,
            status,
            reaped: false,
        })
    }

    fn stop(&mut self) {
        let _terminated = kill_process_group(Pid::from_child(&self.child), Signal::KILL);
        let _killed = self.child.kill();
    }

    fn drain(&mut self) -> Result<()> {
        self.stdout.drain(8 * 1024 * 1024)?;
        self.stderr.drain(8 * 1024 * 1024)?;
        if let Some(channel) = self.status.as_mut() {
            channel.drain(64 * 1024)?;
        }
        Ok(())
    }

    fn finish(mut self, status: Option<i32>, usage: ResourceUsage) -> Result<SandboxOutput> {
        self.reaped = true;
        self.drain()?;
        if status == Some(0)
            && let Some(channel) = &self.status
            && !sandbox_child_started(&String::from_utf8_lossy(&channel.bytes))
        {
            return Err(SandboxError(
                "Sandbox runner did not report starting its command".into(),
            ));
        }
        Ok(SandboxOutput {
            status,
            usage,
            stdout: std::mem::take(&mut self.stdout.bytes),
            stderr: std::mem::take(&mut self.stderr.bytes),
        })
    }
}

fn process_table() -> Result<String> {
    let output = Command::new("/bin/ps")
        .env_clear()
        .env("LC_ALL", "C")
        .args(["-A", "-o", "pid=,ppid=,pgid=,rss=,time="])
        .output()
        .map_err(io_error)?;
    if !output.status.success() {
        return Err(SandboxError("Unable to sample sandbox processes".into()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn supervise(path: &Path, argv: ConfinedArgv, control: Control) -> Result<SandboxOutput> {
    control.check()?;
    let mut process = Process::start(path, argv)?;
    let start = Instant::now();
    let mut usage = ResourceUsage::default();
    let limits = control.limits;
    let interval = sample_interval(&limits);
    let mut next = interval;
    loop {
        let elapsed = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        usage.wall_clock_ms = elapsed;
        control.check()?;
        process.drain()?;
        if let Some(status) = process.child.try_wait().map_err(io_error)? {
            return process.finish(status.code(), usage);
        }
        if next.is_some_and(|at| elapsed >= at) {
            if limits.processes.is_some() || limits.cpu_ms.is_some() || limits.memory_bytes.is_some() {
                usage.record(&process_table()?, process.child.id(), elapsed)?;
            }
            next = interval.map(|ms| elapsed.saturating_add(ms));
        }
        if limits.breached(&usage)?.is_some() {
            process.stop();
            let status = process.child.wait().map_err(io_error)?;
            return process.finish(status.code(), usage);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
