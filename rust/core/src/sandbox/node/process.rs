use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};

use crate::node::field;

fn number(value: &Value, key: &str) -> f64 {
    field(value, key).as_f64().unwrap_or_default()
}

fn parsed(value: &str) -> Option<f64> {
    if value.trim().is_empty() {
        Some(0.0)
    } else {
        value.trim().parse().ok()
    }
}

pub(in crate::sandbox) fn cpu_time(value: &str) -> f64 {
    let (days, parts) = value.split_once('-').map_or((None, value), |(days, rest)| {
        (Some(days), rest.split('-').next().unwrap_or_default())
    });
    let duration = parts.split(':').try_fold(0.0, |total, part| {
        parsed(part).filter(|n| !n.is_nan()).map(|n| total * 60.0 + n)
    });
    let Some(duration) = duration else { return 0.0 };
    let days = days.map_or(0.0, |days| parsed(days).unwrap_or(f64::NAN));
    ((days * 86_400.0 + duration) * 1000.0 + 0.5).floor()
}

struct Row {
    pid: u32,
    ppid: u32,
    group: u32,
    rss: f64,
    cpu: f64,
}

fn rows(table: &str, sample: bool) -> Vec<Row> {
    table
        .lines()
        .filter_map(|line| {
            let mut columns = line.split_whitespace();
            let pid = columns.next()?.parse().ok()?;
            let ppid = columns.next()?.parse().ok()?;
            let group = columns.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let (rss, cpu) = if sample {
                (parsed(columns.next()?).unwrap_or_default(), cpu_time(columns.next()?))
            } else {
                (0.0, 0.0)
            };
            Some(Row {
                pid,
                ppid,
                group,
                rss,
                cpu,
            })
        })
        .collect()
}

fn tree(rows: &[Row], root: u32, sample: bool) -> Vec<u32> {
    let mut children = HashMap::<u32, Vec<u32>>::new();
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for row in rows {
        children.entry(row.ppid).or_default().push(row.pid);
        if !sample && row.group == root && row.pid != root && seen.insert(row.pid) {
            found.push(row.pid);
        }
    }
    let mut queue = VecDeque::from([root]);
    if sample {
        seen.insert(root);
        found.push(root);
    }
    while let Some(pid) = queue.pop_front() {
        for child in children.get(&pid).into_iter().flatten() {
            if *child != root && seen.insert(*child) {
                found.push(*child);
                queue.push_back(*child);
            }
        }
    }
    if sample {
        found.extend(
            rows.iter()
                .filter(|r| r.group == root && seen.insert(r.pid))
                .map(|r| r.pid),
        );
    }
    found
}

pub(in crate::sandbox) fn usage(input: &Value, sample: &Value) -> Value {
    let history = field(input, "history");
    json!({
        "peakMemoryBytes": number(history, "peakMemoryBytes").max(number(sample, "memoryBytes")),
        "peakProcesses": number(history, "peakProcesses").max(number(sample, "processes")),
        "cpuMs": number(history, "cpuMs").max(number(sample, "cpuMs")),
        "wallClockMs": number(input, "now") - number(input, "started"),
    })
}

pub(in crate::sandbox) fn snapshot(table: &Value, root: u32, sample: bool) -> Value {
    let Some(table) = table.as_str() else {
        return if sample {
            json!({ "memoryBytes": 0, "processes": 0, "cpuMs": 0 })
        } else {
            json!([])
        };
    };
    let rows = rows(table, sample);
    let found = tree(&rows, root, sample);
    if !sample {
        return json!(found);
    }
    let usage = rows.into_iter().map(|row| (row.pid, row)).collect::<HashMap<_, _>>();
    let (rss, cpu) = found
        .iter()
        .filter_map(|pid| usage.get(pid))
        .fold((0.0, 0.0), |(rss, cpu), row| (rss + row.rss * 1024.0, cpu + row.cpu));
    json!({ "memoryBytes": rss, "processes": found.len(), "cpuMs": cpu })
}

pub(in crate::sandbox) fn supervision(limits: &Value, facts: &Value) -> Value {
    let alive = field(facts, "alive") == true;
    let has_limits = ["wallClockMs", "memoryBytes", "processes", "cpuMs"]
        .iter()
        .any(|name| limits.get(name).is_some());
    if !alive || !has_limits || field(facts, "pid").is_null() {
        return Value::Null;
    }
    limits.get("intervalMs").cloned().unwrap_or_else(|| json!(250))
}

fn option(options: &Value, key: &str, default: Value) -> Value {
    options.get(key).filter(|v| !v.is_null()).cloned().unwrap_or(default)
}

fn terminate(options: &Value, platform: &Value) -> Value {
    json!({
        "sweep": field(options, "sweep").as_bool().unwrap_or(platform != "linux"),
        "grace": option(options,"graceMs",json!(2000)),
    })
}

fn report(args: &[Value]) -> Value {
    let mut seen = HashSet::new();
    let mut signalled = Vec::new();
    for pid in args
        .first()
        .into_iter()
        .chain(
            args.iter()
                .skip(1)
                .flat_map(|child| child.as_array().into_iter().flatten()),
        )
        .filter_map(Value::as_u64)
    {
        if seen.insert(pid) {
            signalled.push(pid);
        }
    }
    json!({ "strays": signalled.len() > 1, "signalled": signalled })
}

fn stdio(options: &Value, fd: &Value) -> Value {
    let mut entries = vec![option(options, "stdin", json!("ignore")), json!("pipe"), json!("pipe")];
    if let Some(fd) = fd
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|fd| *fd < 65_536)
    {
        entries.resize(entries.len().max(fd + 1), json!("ignore"));
        if let Some(entry) = entries.get_mut(fd) {
            *entry = json!("pipe");
        }
    }
    json!({ "stdio": entries, "detached": option(options,"detached",json!(true)) })
}

pub(in crate::sandbox) fn child_started(text: &str) -> bool {
    text.contains("\"child-pid\"")
}

pub(super) fn call(operation: &str, args: &[Value]) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    let pid = |v: &Value| v.as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or_default();
    let value = match operation {
        "node.cpuTime" => json!(cpu_time(arg(0).as_str().unwrap_or_default())),
        "node.processTable" => json!(arg(0) != "win32" && (arg(2) != true || pid(arg(1)) > 0)),
        "node.sample" => snapshot(arg(0), pid(arg(1)), true),
        "node.descendants" => snapshot(arg(0), pid(arg(1)), false),
        "node.supervision" => supervision(arg(0), arg(1)),
        "node.usage" => usage(arg(0), arg(1)),
        "node.teardown" => terminate(arg(0), arg(1)),
        "node.teardownReport" => report(args),
        "node.stdio" => stdio(arg(0), arg(1)),
        "node.childStarted" => arg(0).as_str().map_or(Value::Null, |s| json!(child_started(s))),
        _ => return Err(format!("Unknown sandbox-node operation '{operation}'")),
    };
    Ok(value)
}

#[cfg(test)]
mod defaults {
    use super::{stdio, terminate};
    use serde_json::{Value, json};
    #[test]
    fn null_and_absent_options_use_the_same_defaults() {
        let supplied = json!({"detached":null,"stdin":null,"graceMs":null});
        assert_eq!(stdio(&supplied, &json!(4)), stdio(&json!({}), &json!(4)));
        assert_eq!(terminate(&supplied, &Value::Null), terminate(&json!({}), &Value::Null));
    }
}
