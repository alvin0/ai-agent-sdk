//! Product benchmark worker. Each workload runs in its own process.
#[path = "product/steady.rs"]
mod steady;
#[path = "product/team.rs"]
mod team;
#[path = "product/transport.rs"]
mod transport;
use ai_agent_sdk::{Agent, Chunk, EndReason, Error, Event, Finish, ModelRequest, Role, tool};
use cpu_time::ProcessTime;
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::json;
use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};
use std::{
    alloc::System,
    env, error, fs,
    hint::black_box,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SHAPES: [Shape; 9] = [
    Shape::new("simple", 0, 0, 1),
    Shape::new("one-tool", 1, 1, 1),
    Shape::new("stream-reader", 0, 0, 600),
    Shape::new("steps-3x4", 3, 4, 1),
    Shape::new("steps-8x12", 8, 12, 1),
    Shape::new("create-session", 0, 0, 0),
    Shape::new("start-runtime", 0, 0, 0),
    Shape::new("runtime-http", 0, 0, 0),
    Shape::new("team-2", 0, 0, 0),
];

#[derive(Clone, Copy)]
struct Shape {
    name: &'static str,
    steps: usize,
    calls: u32,
    deltas: usize,
}

impl Shape {
    const fn new(name: &'static str, steps: usize, calls: u32, deltas: usize) -> Self {
        Self {
            name,
            steps,
            calls,
            deltas,
        }
    }
}

struct SessionJob {
    agent: Agent,
    shape: Shape,
    executed: Arc<AtomicUsize>,
}

#[derive(Deserialize)]
struct Args {
    q: String,
}

impl SessionJob {
    fn new(shape: Shape) -> Result<Self, Error> {
        let executed = Arc::new(AtomicUsize::default());
        let count = executed.clone();
        let schema = json!({"type":"object","properties":{"q":{"type":"string"}},"required":["q"]});
        let lookup = tool("lookup", "Look up a record", schema, move |args: Args, _| {
            count.fetch_add(1, Ordering::Relaxed);
            async move { Ok(json!({"record":args.q})) }
        });
        let agent = Agent::builder("agent")
            .model("fixture", "gpt-6-luna")
            .instructions("Read.")
            .tool(lookup)
            .build()?;
        Ok(Self { agent, shape, executed })
    }

    async fn measure(&self) -> Result<(), Error> {
        let shape = self.shape;
        self.executed.store(0, Ordering::Relaxed);
        let provider = move |request: ModelRequest| {
            let step = request.messages.iter().filter(|m| m.role() == Role::Assistant).count();
            stream::iter(shape.chunks(step)).then(move |chunk| shape.supply(chunk))
        };
        let mut session = self.agent.session().model_provider("fixture", provider).open()?;
        if shape.deltas == 0 {
            assert!(black_box(&session).history().is_empty());
            return Ok(());
        }
        let reply = if shape.deltas > 1 {
            let mut reader = session.stream("hi");
            let mut events = Vec::new();
            while let Some(item) = reader.next().await {
                let event = item?;
                let name = event.kind();
                let record = match event {
                    Event::TextDelta { index, text } | Event::TextEnd { index, text } => Some((index, text)),
                    _ => None,
                };
                events.push((name, record));
            }
            let count = events.iter().filter(|(name, _)| *name == "text-delta").count();
            assert_eq!(count, shape.deltas);
            black_box(events);
            reader.finish().await?
        } else {
            session.run("hi").await?
        };
        let calls = shape.steps * usize::try_from(shape.calls).unwrap_or_default();
        assert_eq!(reply.reason, EndReason::Completed);
        assert_eq!(reply.text, "word ".repeat(shape.deltas));
        assert_eq!(usize::try_from(reply.tool_calls).ok(), Some(calls));
        assert_eq!(self.executed.load(Ordering::Relaxed), calls);
        assert_eq!(reply.report.model_calls, shape.steps + 1);
        Ok(())
    }
}

impl Shape {
    async fn supply(self, chunk: Chunk) -> Result<Chunk, Error> {
        if self.deltas > 1 && matches!(chunk, Chunk::Delta { .. }) {
            tokio::task::yield_now().await;
        }
        Ok(chunk)
    }

    fn chunks(self, step: usize) -> Vec<Chunk> {
        let mut chunks = Vec::new();
        let reason = if step < self.steps {
            for i in 0..self.calls {
                let id = format!("call-{step}-{i}");
                chunks.push(Chunk::tool_call(i, &id, "lookup", json!({"q":id})));
            }
            Finish::ToolCalls
        } else {
            chunks.push(Chunk::text_start(0));
            chunks.extend((0..self.deltas).map(|_| Chunk::delta(0, "word ")));
            chunks.push(Chunk::text_end(0, "word ".repeat(self.deltas)));
            Finish::Stop
        };
        chunks.push(Chunk::usage(5, 2));
        chunks.push(Chunk::Finish(reason));
        chunks
    }
}

fn peak_kib() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:"))?;
    peak.split_whitespace().next()?.parse().ok()
}

enum Job {
    Session(SessionJob),
    Team(team::Pair),
    Runtime,
    Http(transport::Http),
}

impl Job {
    async fn open(shape: Shape) -> Result<Self, Error> {
        match shape.name {
            "runtime-http" => Ok(Self::Http(transport::Http::open().await?)),
            "start-runtime" => Ok(Self::Runtime),
            "team-2" => Ok(Self::Team(team::Pair::new()?)),
            _ => Ok(Self::Session(SessionJob::new(shape)?)),
        }
    }

    async fn measure(&self) -> Result<(), Error> {
        match self {
            Self::Session(job) => job.measure().await,
            Self::Runtime => transport::start_runtime().await,
            Self::Team(team) => team.measure().await,
            Self::Http(http) => http.measure().await,
        }
    }

    async fn close(self) -> Result<(), Error> {
        if let Self::Http(http) = self {
            http.close().await?;
        }
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn error::Error>> {
    let cpu = ProcessTime::now();
    let short = env::args().any(|arg| arg == "--short");
    if let Some(shape) = SHAPES.into_iter().find(|s| env::args().any(|a| a == s.name)) {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(steady::run(shape, short, cpu))?;
        return Ok(());
    }
    for shape in SHAPES {
        let mut command = Command::new(env::current_exe()?);
        command.arg(shape.name);
        if short {
            command.arg("--short");
        }
        if !command.status()?.success() {
            return Err(format!("benchmark failed for {}", shape.name).into());
        }
    }
    Ok(())
}
