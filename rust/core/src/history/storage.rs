//! History storage limits and restore planning.
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

const DEFAULT_ENTRIES: u32 = 100_000;
const DEFAULT_ENTRY_BYTES: u32 = 16 * 1024 * 1024;
const DEFAULT_BYTES: u32 = 128 * 1024 * 1024;
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// Limits on committed journal entries, including hidden entries. Byte sizes are serialized UTF-8.
#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryLimits {
    /// Maximum number of entries. Defaults to 100,000.
    pub max_entries: Option<u64>,
    /// Largest single entry. Defaults to 16 MiB and must fit within max_bytes.
    pub max_entry_bytes: Option<u64>,
    /// Maximum total size. Defaults to 128 MiB.
    pub max_bytes: Option<u64>,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Resolved {
    pub(crate) entries: u64,
    pub(crate) entry_bytes: u64,
    pub(crate) bytes: u64,
}

impl HistoryLimits {
    pub(crate) fn resolve(&self) -> Result<Resolved, Fault> {
        Resolved::new(
            count("maxEntries", self.max_entries.unwrap_or(u64::from(DEFAULT_ENTRIES)))?,
            count(
                "maxEntryBytes",
                self.max_entry_bytes.unwrap_or(u64::from(DEFAULT_ENTRY_BYTES)),
            )?,
            count("maxBytes", self.max_bytes.unwrap_or(u64::from(DEFAULT_BYTES)))?,
        )
    }
}

/// The preflight budget accepts input up to the larger of the caller and default limits.
/// The final budget applies after pruning. Neither pass can remove rows.
pub(crate) fn pre_retention<T: Copy + PartialOrd + From<u32>>(entries: T, entry: T, total: T) -> [T; 3] {
    let larger = |value: T, floor: T| if value > floor { value } else { floor };
    let entry = larger(entry, DEFAULT_ENTRY_BYTES.into());
    [
        larger(entries, DEFAULT_ENTRIES.into()),
        entry,
        larger(larger(total, DEFAULT_BYTES.into()), entry),
    ]
}

impl Resolved {
    pub(crate) fn before_pruning(&self) -> Self {
        let [entries, entry_bytes, bytes] = pre_retention(self.entries, self.entry_bytes, self.bytes);
        Self {
            entries,
            entry_bytes,
            bytes,
        }
    }

    fn new(entries: u64, entry_bytes: u64, bytes: u64) -> Result<Self, Fault> {
        if entry_bytes > bytes {
            return Err(Fault::new(
                "RangeError",
                "history maxEntryBytes must not exceed maxBytes",
            ));
        }
        Ok(Self {
            entries,
            entry_bytes,
            bytes,
        })
    }
}

fn count(name: &str, value: u64) -> Result<u64, Fault> {
    (1..=MAX_SAFE_INTEGER)
        .contains(&value)
        .then_some(value)
        .ok_or_else(|| Fault::new("RangeError", format!("history {name} must be a positive safe integer")))
}

fn read_limit(input: Option<&Value>, name: &str, default: u64) -> Result<u64, Fault> {
    let Some(value) = input else {
        return Ok(default);
    };
    count(name, value.as_u64().unwrap_or_default())
}

pub(crate) fn limits(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut read = |name, default| {
        let value = host(name, Value::Null)?;
        if value.is_null() {
            return Ok(default);
        }
        read_limit(Some(&value), name, default)
    };
    let max_entries = read("maxEntries", u64::from(DEFAULT_ENTRIES))?;
    let max_entry_bytes = read("maxEntryBytes", u64::from(DEFAULT_ENTRY_BYTES))?;
    let max_bytes = read("maxBytes", u64::from(DEFAULT_BYTES))?;
    Resolved::new(max_entries, max_entry_bytes, max_bytes)?;
    Ok(json!({ "maxEntries": max_entries, "maxEntryBytes": max_entry_bytes, "maxBytes": max_bytes }))
}

fn restore(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input.get("object").and_then(Value::as_bool) != Some(true) {
        return Err(Fault::new("TypeError", "history snapshot must be an object"));
    }
    if host("version", Value::Null)?.as_u64() != Some(1) {
        return Err(Fault::new("TypeError", "unsupported history snapshot version"));
    }
    let length = host("entries", Value::Null)?;
    let length = length
        .as_u64()
        .ok_or_else(|| Fault::new("TypeError", "history snapshot entries must be an array"))?;
    let max_entries = read_limit(input.get("maxEntries"), "maxEntries", u64::from(DEFAULT_ENTRIES))?;
    snapshot_length(length, max_entries)?;
    Ok(Value::Null)
}

pub(crate) fn snapshot_length(length: u64, max_entries: u64) -> Result<(), Fault> {
    if length > max_entries {
        return Err(Fault::new(
            "RangeError",
            format!("history snapshot exceeds the {max_entries}-entry limit"),
        ));
    }
    Ok(())
}

pub(crate) const fn snapshot_prefix(entry: bool) -> &'static str {
    if entry {
        "history snapshot entry exceeds the "
    } else {
        "history snapshot exceeds the "
    }
}

pub(crate) fn check_date(
    path: &str,
    raw: Option<&str>,
    canonical: impl FnOnce(&str) -> Result<bool, Fault>,
) -> Result<(), Fault> {
    let text = raw
        .filter(|text| !crate::provider_http::policy::js_trim(text).is_empty())
        .ok_or_else(|| Fault::new("TypeError", format!("{path} must be a non-empty string")))?;
    if !canonical(text)? {
        return Err(Fault::new("TypeError", format!("{path} must be an ISO timestamp")));
    }
    Ok(())
}

fn timestamp(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let path = input.get("path").and_then(Value::as_str).unwrap_or_default();
    check_date(path, input.get("value").and_then(Value::as_str), |text| {
        Ok(host("canonicalDate", json!(text))?.as_str() == Some(text))
    })?;
    Ok(Value::Null)
}

pub(crate) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "historyLimits" => limits(host),
        "historyRestore" => restore(input, host),
        "historyCapacity" => capacity(input),
        "historyTimestamp" => timestamp(input, host),
        _ => Err(Fault::new("TypeError", "Unknown history storage operation")),
    }
}

pub(crate) const ENTRY_PREFIX: &str = "history entry exceeds the ";
pub(crate) fn entry_too_large<T: PartialOrd>(bytes: T, maximum: T) -> bool {
    bytes > maximum
}

/// Measure entry and aggregate limits in journal order.
pub fn check_bytes(sizes: &[f64], mut total: f64, max_entry_bytes: f64, max_bytes: f64) -> [f64; 2] {
    for &size in sizes {
        if entry_too_large(size, max_entry_bytes) {
            return [1.0, total];
        }
        total += size;
        if total > max_bytes {
            return [2.0, total];
        }
    }
    [0.0, total]
}

fn capacity(input: &Value) -> Result<Value, Fault> {
    let number = |index| input.get(index).and_then(Value::as_u64).unwrap_or_default();
    let max = number(2);
    if number(0).saturating_add(number(1)) > max {
        return Err(Fault::new(
            "RangeError",
            format!("history reached its {max}-entry limit"),
        ));
    }
    Ok(Value::Null)
}

/// Select old images in journal order and apply host-provided substitutions.
pub(crate) fn prune(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let counts = input
        .get("counts")
        .and_then(Value::as_array)
        .ok_or_else(|| Fault::new("TypeError", "Missing history image counts"))?;
    let total: u64 = counts.iter().filter_map(Value::as_u64).sum();
    let limit = input.get("limit").and_then(Value::as_u64).unwrap_or_default();
    let mut remaining = if input.get("keepLatest") == Some(&Value::Bool(true)) {
        total.saturating_sub(limit)
    } else {
        limit
    };
    let mut images_pruned = 0;
    let mut bytes_saved = 0.0;
    let mut byte_delta = 0.0;
    for (index, value) in counts.iter().enumerate() {
        if remaining == 0 {
            break;
        }
        let count = remaining.min(value.as_u64().unwrap_or_default());
        if count == 0 {
            continue;
        }
        let metrics = host("prune", json!([index, count]))?;
        let removed = metrics.get(0).and_then(Value::as_u64).unwrap_or_default();
        remaining = remaining.saturating_sub(removed);
        images_pruned += removed;
        bytes_saved += metrics.get(1).and_then(Value::as_f64).unwrap_or_default();
        byte_delta += metrics.get(2).and_then(Value::as_f64).unwrap_or_default();
    }
    Ok(json!({ "imagesPruned": images_pruned, "bytesSaved": bytes_saved, "byteDelta": byte_delta }))
}

/// Non-JSON primitives carry a typeof tag and, for numbers outside JSON,
/// their JS spelling. Never invoke an object's toJSON to classify a limit.
pub(crate) fn limit_value(field: &Value) -> Value {
    match field.get(0).and_then(Value::as_str) {
        Some("undefined" | "null") => Value::Null,
        Some("number") => field.get(1).filter(|v| v.is_number()).unwrap_or(field).clone(),
        _ => field.clone(),
    }
}

pub fn admission(packet: &str) -> String {
    static DEFAULTS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if packet == r#"[["undefined"],["undefined"],["undefined"]]"# {
        return DEFAULTS.get_or_init(|| admission_packet(packet)).clone();
    }
    admission_packet(packet)
}

fn admission_packet(packet: &str) -> String {
    let Ok(values) = serde_json::from_str::<[Value; 3]>(&crate::js_json_utf16::encode(packet)) else {
        return json!({"error":{"kind":"TypeError","message":"invalid history limit packet"}}).to_string();
    };
    let mut fields = values.iter().map(limit_value);
    match limits(&mut |_, _| Ok(fields.next().unwrap_or(Value::Null))) {
        Ok(resolved) => json!({"limits":resolved,"first":1,"afterFirst":2,"surface":"append","generation":0}),
        Err(fault) => json!({"error":{"kind":fault.name,"message":fault.message}}),
    }
    .to_string()
}
