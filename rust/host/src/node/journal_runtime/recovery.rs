use super::{TokioHost, io_error, list, path};
use crate::core::{
    io::{AbortSignal, HostError, Value, bridge::sync_policy::Fault},
    observability::companion::{dispatch, recover},
};
use serde_json::json;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::Path,
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::fs;

type Records = Rc<RefCell<HashMap<String, Vec<Value>>>>;

pub(super) async fn read(host: &TokioHost, root: &Path, signal: &AbortSignal) -> Result<Value, HostError> {
    let plan = report(host, root, signal).await?;
    Ok(plan.get("records").cloned().unwrap_or_default())
}

pub(crate) async fn report(host: &TokioHost, root: &Path, signal: &AbortSignal) -> Result<Value, HostError> {
    let root = root.to_path_buf();
    let records = Records::default();
    let host = TokioHost::from_client(host.client.clone())
        .with_callback("journal.list", {
            let root = root.clone();
            async move |_, _| list(&root).await.map_err(|error| io_error(&error))
        })
        .with_callback("journal.read", {
            let root = root.clone();
            let records = records.clone();
            async move |name, _| {
                let (lines, truncated) = segment(&root, &name).await?;
                let entries = lines
                    .iter()
                    .enumerate()
                    .map(|(index, line)| frame(&name, index, line))
                    .collect::<Vec<_>>();
                let summary = entries.iter().map(metadata).collect::<Vec<_>>();
                records
                    .borrow_mut()
                    .insert(name.as_str().unwrap_or_default().into(), entries);
                Ok(json!({"lines": summary, "truncated": truncated}))
            }
        })
        .with_callback("journal.quarantine", async move |value, _| {
            quarantine(&root, &value).await
        })
        .with_callback("journal.corrupt", async |value, _| {
            let name = value.get("name").and_then(Value::as_str).unwrap_or_default();
            Err(fault(
                "corrupt",
                &format!("runtime journal segment {name} has mid-file corruption"),
            ))
        });
    let plan = recover(&host, true, signal).await?;
    let records = records.borrow();
    let rows = plan
        .get("records")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = entry.get(0)?.as_str()?;
            let line = usize::try_from(entry.get(1)?.as_u64()?).ok()?;
            records.get(name)?.get(line)
        })
        .collect::<Vec<_>>();
    Ok(json!({"records":rows,"truncatedSegments":plan.get("truncatedSegments"),
        "quarantinedSegments":plan.get("quarantinedSegments")}))
}

async fn segment(root: &Path, name: &Value) -> Result<(Vec<String>, bool), HostError> {
    let file = root.join(path(name));
    let info = fs::symlink_metadata(&file).await.map_err(|error| io_error(&error))?;
    if !info.is_file() || info.is_symlink() {
        return Err(fault("io", "runtime journal segment is not a regular file"));
    }
    if info.len() > 65 * 1024 * 1024 {
        return Err(fault("corrupt", "runtime journal segment exceeds recovery bound"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let permissions = std::fs::Permissions::from_mode(0o600);
        fs::set_permissions(&file, permissions)
            .await
            .map_err(|error| io_error(&error))?;
    }
    let bytes = fs::read(&file).await.map_err(|error| io_error(&error))?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    let truncated = !text.is_empty() && !text.ends_with('\n');
    if truncated {
        let boundary = text.rfind('\n').map_or(0, |index| index + 1);
        let opened = fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .await
            .map_err(|error| io_error(&error))?;
        opened
            .set_len(boundary as u64)
            .await
            .map_err(|error| io_error(&error))?;
        text.truncate(boundary);
    }
    Ok((
        text.strip_suffix('\n')
            .map_or_else(Vec::new, |text| text.split('\n').map(str::to_owned).collect()),
        truncated,
    ))
}

fn frame(name: &Value, index: usize, line: &str) -> Value {
    dispatch(
        "journal.runtimeRead",
        &json!({"line": line, "segment": name, "lineNumber": index + 1}),
        &mut effect,
    )
    .unwrap_or_default()
}

pub(crate) fn effect(kind: &str, value: Value) -> Result<Value, Fault> {
    match kind {
        "parse" => serde_json::from_str(value.as_str().unwrap_or_default())
            .map_err(|error| Fault::new("SyntaxError", error.to_string())),
        "isoDate" => Ok(json!(value.as_str().is_some_and(iso_date))),
        _ => Err(Fault::invalid("unknown journal recovery effect")),
    }
}

fn iso_date(value: &str) -> bool {
    let Some((year, sign, time)) = iso_year(value) else {
        return false;
    };
    let Some((month, time)) = split_number(time, 2, '-') else {
        return false;
    };
    let Some((day, time)) = split_number(time, 2, 'T') else {
        return false;
    };
    let Some((hour, time)) = split_number(time, 2, ':') else {
        return false;
    };
    let Some((minute, time)) = split_number(time, 2, ':') else {
        return false;
    };
    let Some((second, time)) = split_number(time, 2, '.') else {
        return false;
    };
    let Some((millisecond, "")) = split_number(time, 3, 'Z') else {
        return false;
    };
    let february = super::days_in_year(u64::from(year)) == 366;
    let month_days = match month {
        2 => {
            if february {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    let within_time_clip = match sign {
        '+' => {
            year < 275_760
                || (year == 275_760 && (month, day, hour, minute, second, millisecond) <= (9, 13, 0, 0, 0, 0))
        }
        '-' => year < 271_821 || (year == 271_821 && (month, day) >= (4, 20)),
        _ => true,
    };
    within_time_clip && (1..=month_days).contains(&day) && hour < 24 && minute < 60 && second < 60
}

fn iso_year(value: &str) -> Option<(u32, char, &str)> {
    let sign = value.chars().next()?;
    if matches!(sign, '+' | '-') {
        let (year, time) = split_number(value.strip_prefix(sign)?, 6, '-')?;
        let canonical = if sign == '+' { year > 9999 } else { year > 0 };
        canonical.then_some((year, sign, time))
    } else {
        let (year, time) = split_number(value, 4, '-')?;
        Some((year, ' ', time))
    }
}

fn split_number(text: &str, width: usize, separator: char) -> Option<(u32, &str)> {
    let (number, suffix) = text.split_at_checked(width)?;
    Some((decimal(number)?, suffix.strip_prefix(separator)?))
}

fn decimal(value: &str) -> Option<u32> {
    value
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| value.parse().ok())
        .flatten()
}

fn metadata(entry: &Value) -> Value {
    if let (Some(key), Some(payload)) = (entry.get("key"), entry.get("payloadJson")) {
        json!({"key": key.to_string(), "payload": payload.to_string()})
    } else {
        Value::Null
    }
}

async fn quarantine(root: &Path, value: &Value) -> Result<Value, HostError> {
    let name = value.get("name").and_then(Value::as_str).unwrap_or_default();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let target = format!("{name}.corrupt-{timestamp}");
    fs::rename(root.join(name), root.join(&target))
        .await
        .map_err(|error| io_error(&error))?;
    Ok(json!(target))
}

fn fault(kind: &str, message: &str) -> HostError {
    HostError::Callback(json!({"nodeFault": kind, "message": message}))
}
