//! One timed operation per sample. Keep warm-up windows separate from the measured distribution.
use super::{GLOBAL, Job, peak_kib};
use ai_agent_sdk::Error;
use cpu_time::ProcessTime;
use serde::Serialize;
use serde_json::json;
use stats_alloc::Region;
use std::{fs, time::Instant};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    cpu_ms: f64,
    elapsed_ms: f64,
    allocations: usize,
    reallocations: usize,
    bytes_allocated: usize,
    load: f64,
}

fn load() -> Result<f64, Error> {
    let line = fs::read_to_string("/proc/loadavg").map_err(|error| Error::host(error.to_string()))?;
    line.split_whitespace()
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| Error::host("missing 1m load"))
}

async fn sample(job: &Job, load: f64) -> Result<Sample, Error> {
    let region = Region::new(GLOBAL);
    let cpu = ProcessTime::now();
    let wall = Instant::now();
    job.measure().await?;
    let elapsed_ms = wall.elapsed().as_secs_f64() * 1000.;
    let cpu_ms = cpu.elapsed().as_secs_f64() * 1000.;
    let stats = region.change();
    Ok(Sample {
        cpu_ms,
        elapsed_ms,
        allocations: stats.allocations,
        reallocations: stats.reallocations,
        bytes_allocated: stats.bytes_allocated,
        load,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    operations: usize,
    median_cpu_ms: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Warmup {
    operations: usize,
    windows: Vec<Window>,
    elapsed_ms: f64,
    max_load1: f64,
    stable: bool,
}

fn stable(windows: &[Window]) -> bool {
    if windows.len() < 3 {
        return false;
    }
    let recent = windows.iter().rev().take(3).map(|window| window.median_cpu_ms);
    let min = recent.clone().fold(f64::INFINITY, f64::min);
    min > 0. && recent.fold(0., f64::max) <= 1.10 * min
}

async fn window(job: &Job, millis: f64) -> Result<Window, Error> {
    let start = Instant::now();
    let mut times = Vec::new();
    while times.len() < 8 || start.elapsed().as_secs_f64() * 1000. < millis {
        times.push(sample(job, 0.).await?.cpu_ms);
    }
    times.sort_unstable_by(f64::total_cmp);
    let median = times
        .get(times.len().saturating_sub(1) / 2)
        .ok_or_else(|| Error::host("missing median"))?;
    Ok(Window {
        operations: times.len(),
        median_cpu_ms: *median,
    })
}

async fn warm(job: &Job, short: bool) -> Result<Warmup, Error> {
    let (min, span, max) = if short {
        (150., 40., 2000.)
    } else {
        (3000., 250., 30000.)
    };
    let start = Instant::now();
    let mut windows = Vec::new();
    let mut max_load1 = load()?;
    loop {
        windows.push(window(job, span).await?);
        max_load1 = max_load1.max(load()?);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.;
        let stable = elapsed_ms >= min && stable(&windows);
        if stable || elapsed_ms >= max {
            return Ok(Warmup {
                operations: windows.iter().map(|row| row.operations).sum(),
                windows,
                elapsed_ms,
                max_load1,
                stable,
            });
        }
    }
}

pub(super) async fn run(shape: super::Shape, short: bool, cpu: ProcessTime) -> Result<(), Error> {
    let job = Job::open(shape).await?;
    let warmup = warm(&job, short).await?;
    let mut samples = Vec::new();
    for _ in 0..if short { 25 } else { 100 } {
        samples.push(sample(&job, load()?).await?);
    }
    job.close().await?;
    let report = json!({
        "rustc":env!("PRODUCT_RUSTC"), "workload": shape.name, "samples":samples, "peakKiB":peak_kib(),
        "warmup":warmup, "processMs":cpu.elapsed().as_secs_f64() * 1000.,
    });
    println!("{report}");
    Ok(())
}
