//! Shared supervision projections for a native process host.
use super::{
    commands::{ResourceLimits, ResourceUsage},
    contract::SandboxError,
    node,
};
use serde_json::{Value, json};

/// Whether bubblewrap reported starting its command on the dedicated status channel.
pub fn sandbox_child_started(status: &str) -> bool {
    node::process::child_started(status)
}

/// Parse a process table CPU time in milliseconds. Malformed times count as zero.
pub fn parse_cpu_time(text: &str) -> u64 {
    node::process::cpu_time(text).to_string().parse().unwrap_or_default()
}

/// Sampling interval used when any resource has a limit. No sampling otherwise.
pub fn sample_interval(limits: &ResourceLimits) -> Option<u64> {
    let mut fields = json!(limits);
    fields.as_object_mut()?.retain(|_, v| !v.is_null());
    node::process::supervision(&fields, &json!({"alive":true,"pid":1})).as_u64()
}

impl ResourceUsage {
    /// Update the high-water marks from POSIX pid, ppid, pgid, rss and time columns.
    pub fn record(&mut self, table: &str, root: u32, elapsed_ms: u64) -> Result<(), SandboxError> {
        let input = json!({"history":self,"now":elapsed_ms,"started":0});
        let sample = node::process::snapshot(&json!(table), root, true);
        let usage = node::process::usage(&input, &sample);
        self.wall_clock_ms = elapsed_ms;
        self.cpu_ms = integer(&usage, "cpuMs")?;
        self.peak_memory_bytes = integer(&usage, "peakMemoryBytes")?;
        self.peak_processes = integer(&usage, "peakProcesses")?;
        Ok(())
    }
}

fn integer<T: std::str::FromStr>(usage: &Value, field: &str) -> Result<T, SandboxError> {
    usage
        .get(field)
        .and_then(Value::as_f64)
        .and_then(|value| value.to_string().parse().ok())
        .ok_or_else(|| SandboxError("Invalid sandbox resource sample".into()))
}
