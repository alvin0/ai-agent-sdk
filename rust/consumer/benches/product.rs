//! Offline shapes from scripts/perf/product/agents.mjs. One process per shape.
use ai_agent_sdk::{Agent, Chunk, EndReason, Error, Event, Finish, ModelRequest, Role, tool};
use cpu_time::ProcessTime;
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::json;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{
    alloc::System,
    env, error, fs,
    hint::black_box,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const ROUNDS: u32 = 25;
const SHAPES: [Shape; 6] = [
    Shape::new("simple", 0, 0, 1),
    Shape::new("one-tool", 1, 1, 1),
    Shape::new("stream-reader", 0, 0, 600),
    Shape::new("steps-3x4", 3, 4, 1),
    Shape::new("steps-8x12", 8, 12, 1),
    Shape::new("create-session", 0, 0, 0),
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

struct Job {
    agent: Agent,
    shape: Shape,
    executed: Arc<AtomicUsize>,
}

#[derive(Deserialize)]
struct Args {
    q: String,
}

impl Job {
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

async fn run(shape: Shape) -> Result<(), Error> {
    let job = Job::new(shape)?;
    let warmup = Instant::now();
    let mut operations = 0_u32;
    while operations < 40 || warmup.elapsed() < Duration::from_secs(3) {
        job.measure().await?;
        operations += 1;
    }
    let batch = (operations / 120).max(1);
    let mut samples = Vec::new();
    for _ in 0..ROUNDS {
        let region = Region::new(GLOBAL);
        let cpu = ProcessTime::now();
        let wall = Instant::now();
        for _ in 0..batch {
            job.measure().await?;
        }
        let elapsed = wall.elapsed();
        let cpu = cpu.elapsed();
        let stats = region.change();
        let us = |d: Duration| d.as_secs_f64() * 1e6 / f64::from(batch);
        samples.push(json!({"cpuUs": us(cpu), "elapsedUs": us(elapsed),
            "batchAllocations":stats.allocations,"batchReallocations":stats.reallocations,
            "batchBytes":stats.bytes_allocated}));
    }
    println!(
        "{}",
        json!({"workload":shape.name,"warmup":operations,"batch":batch,"rounds":ROUNDS,
        "networkMs":0,"samples":samples,"peakKiB":peak_kib()})
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn error::Error>> {
    if let Some(shape) = SHAPES.into_iter().find(|s| env::args().any(|a| a == s.name)) {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?
            .block_on(run(shape))?;
        return Ok(());
    }
    let rust = Command::new("rustc").arg("-V").output()?;
    println!(
        "{}",
        json!({"os":env::consts::OS,"arch":env::consts::ARCH,"rustc":String::from_utf8(rust.stdout)?.trim(),
        "cpus":std::thread::available_parallelism()?.get(),"runtime":"current_thread",
        "debug":cfg!(debug_assertions),"allocator":"stats_alloc/System","warmup":"at least 40 operations and 3s"})
    );
    for shape in SHAPES {
        let status = Command::new(env::current_exe()?).arg(shape.name).status()?;
        if !status.success() {
            return Err(format!("benchmark failed for {}", shape.name).into());
        }
    }
    Ok(())
}
