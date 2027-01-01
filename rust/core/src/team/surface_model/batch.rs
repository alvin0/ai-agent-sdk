use super::*;
use std::collections::HashSet;

const LIMIT: f64 = super::batch_limits::BATCH_PAYLOAD_BYTES;

pub(super) fn call(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    match op {
        "batch.metadata" => metadata(input, host),
        "batch.parse" => parse(input, host),
        "batch.ids" => ids(input),
        "batch.payload" => payload(input, host),
        "batch.budget" => budget(input, host),
        "batch.modelResults" => Ok(json!(array(input).iter().map(model_result).collect::<Vec<_>>())),
        _ => Err(error("Unknown batch tool operation")),
    }
}

pub(in crate::team) fn timeout_ms(spawn: f64, wait: f64) -> f64 {
    (spawn + wait).min(f64::from(crate::leaf::constants::MAX_TIMER_MS))
}

fn metadata(input: &Value, host: &mut Effect<'_>) -> Reply {
    Ok(batch_metadata(
        number(input, "maxWorkers") + number(input, "maxQueued"),
        host("roles", NIL)?,
        field(input, "spawn").as_f64().zip(field(input, "wait").as_f64()),
    ))
}

pub(in crate::team) fn batch_metadata(max_items: f64, roles: Value, timeouts: Option<(f64, f64)>) -> Value {
    let description = concat!(
        "Fan out only for many independent items that exceed one context or need many sequential steps. ",
        "Otherwise work directly or use spawn_agent. Brief objective, inputs, output, disjoint writes, verification. ",
        "Overflow queues FIFO. No dependencies or peer waits on queued tasks. ",
        "join=true returns results/coverage; otherwise pushed. In-call abort cancels queue; returns ids.",
    );
    let mut item = json!({
        "name":{"type":"string","description":"Optional unique address."},
        "item_id":{"type":"string","description":"Unique coverage id; defaults to address."},
        "task":{"type":"string","description":"Self-contained brief; let the worker read its inputs."},
        "context":{"type":"string","enum":["fresh","fork"]},
        "writes":{"type":"array","items":{"type":"string"},"description":"Omit for read-only."},
    });
    if let (Some(item), Value::Object(roles)) = (item.as_object_mut(), roles) {
        item.extend(roles);
    }
    let fields = json!({
        "tasks":{"type":"array","minItems":1,"maxItems":max_items,
            "items":tools::schema(item,&["task"])},
        "join":{"type":"boolean","description":"Wait for this batch in the same call. Default false."},
    });
    let mut metadata =
        json!({"name":"spawn_agents","description":description,"parameters":tools::schema(fields,&["tasks"])});
    if let Some((spawn, wait)) = timeouts {
        set(&mut metadata, "timeoutMs", json!(timeout_ms(spawn, wait)));
    }
    metadata
}

fn parse(input: &Value, host: &mut Effect<'_>) -> Reply {
    let error = |message| Fault::new("TypeError", message);
    if input != true {
        return Err(error("spawn_agents arguments must be an object"));
    }
    if array(&host("keys", NIL)?)
        .iter()
        .any(|key| key != "tasks" && key != "join")
    {
        return Err(error("unknown spawn_agents field"));
    }
    let count = host("count", NIL)?.as_u64().unwrap_or_default();
    if count == 0 {
        return Err(error("spawn_agents tasks must be a non-empty array"));
    }
    let join = host("join", NIL)?;
    if !join.is_null() && !join.is_boolean() {
        return Err(error("join must be a boolean"));
    }
    let mut tasks = Vec::new();
    let mut ids = Vec::new();
    for index in 0..count {
        let item = host("item", json!(index))?;
        tasks.push(field(&item, "task").clone());
        ids.push(field(&item, "id").clone());
    }
    Ok(json!({"tasks":tasks,"ids":ids,"join":join==true}))
}

fn ids(input: &Value) -> Reply {
    let items = array(field(input, "ids"));
    let names = array(field(input, "names"));
    let mut unique = HashSet::new();
    let mut ids = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let id = items.get(index).filter(|id| !id.is_null()).unwrap_or(name);
        if !unique.insert(id.as_str().unwrap_or_default()) {
            return Err(Fault::new("TypeError", "duplicate batch item_id"));
        }
        ids.push(id);
    }
    Ok(json!(ids))
}

pub(in crate::team) fn model_result(entry: &Value) -> Value {
    let status = field(entry, "status");
    let mut result = json!({"target":field(entry,"worker"),"status":status});
    if let (Some(result), Some(entry)) = (result.as_object_mut(), entry.as_object()) {
        result.extend(
            entry
                .iter()
                .filter(|(field, _)| !matches!(field.as_str(), "worker" | "status" | "text" | "error"))
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
    if status == "completed" {
        set(&mut result, "result", field(entry, "text").clone());
    } else {
        set(&mut result, "partial_result", field(entry, "text").clone());
        set(
            &mut result,
            "error",
            entry
                .get("error")
                .filter(|value| !value.is_null())
                .unwrap_or(status)
                .clone(),
        );
    }
    result
}

fn payload(input: &Value, host: &mut Effect<'_>) -> Reply {
    payload_with(input, |facts| host("size", facts))
}

pub(crate) fn owned_payload(input: &Value) -> Reply {
    fn size(value: &Value) -> Result<usize, Fault> {
        serde_json::to_string(value)
            .map(|encoded| crate::js_json_utf16::decode_with(encoded, true).len())
            .map_err(|error| Fault::new("TypeError", error.to_string()))
    }
    payload_with(input, |facts| {
        let lengths = |name| {
            array(field(&facts, name))
                .iter()
                .map(size)
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(json!({
            "payload": size(field(&facts, "payload"))?,
            "metadata": lengths("metadata")?,
            "workers": lengths("workers")?,
            "results": lengths("results")?,
        }))
    })
}

fn payload_with(input: &Value, sizes: impl FnOnce(Value) -> Reply) -> Reply {
    let workers = array(field(input, "workers"));
    let results = array(field(input, "results"));
    let mut metadata: Vec<_> = workers
        .iter()
        .map(|worker| json!({"target":field(worker,"target"),"status":field(worker,"status")}))
        .collect();
    let mut payload = json!({"workers":metadata,"coverage":field(input,"coverage")});
    if let (Some(out), Some(flags)) = (payload.as_object_mut(), field(input, "flags").as_object()) {
        out.extend(
            flags
                .iter()
                .filter(|(key, _)| key.as_str() != "guidance")
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        if let Some(guidance) = flags.get("guidance") {
            out.insert("guidance".into(), guidance.clone());
        }
    }
    set(&mut payload, "results", json!([]));
    set(
        &mut payload,
        "omitted",
        json!(workers.iter().map(|worker| field(worker, "target")).collect::<Vec<_>>()),
    );
    let bytes = sizes(json!({"payload":payload,"metadata":metadata,"workers":workers,"results":results}))?;
    let mut remaining = LIMIT - number(&bytes, "payload");
    let mut present = HashSet::new();
    let mut omitted = Vec::new();
    let mut retained = Vec::new();
    let worker_bytes = array(field(&bytes, "workers"));
    let metadata_bytes = array(field(&bytes, "metadata"));
    for (((worker, entry), size), meta) in workers.iter().zip(&mut metadata).zip(worker_bytes).zip(metadata_bytes) {
        let cost = size.as_f64().unwrap_or_default() - meta.as_f64().unwrap_or_default();
        if cost <= remaining {
            *entry = worker.clone();
            remaining -= cost;
        } else {
            omit(worker, &mut present, &mut omitted);
        }
    }
    for (result, size) in results.iter().zip(array(field(&bytes, "results"))) {
        let cost = size.as_f64().unwrap_or_default() + f64::from(!retained.is_empty());
        if cost <= remaining {
            retained.push(result);
            remaining -= cost;
        } else {
            omit(result, &mut present, &mut omitted);
        }
    }
    set(&mut payload, "workers", json!(metadata));
    set(&mut payload, "results", json!(retained));
    set(&mut payload, "omitted", json!(omitted));
    Ok(payload)
}

fn omit<'a>(entry: &'a Value, present: &mut HashSet<&'a str>, omitted: &mut Vec<&'a str>) {
    let name = text(entry, "target");
    if present.insert(name) {
        omitted.push(name);
    }
}

fn budget(input: &Value, host: &mut Effect<'_>) -> Reply {
    let worst = mandatory(
        array(field(input, "targets")),
        field(input, "ids"),
        input.get("guidance").cloned(),
    );
    fits(host("bytes", worst)?.as_f64().unwrap_or_default()).map_err(|reason| Fault::new("TypeError", reason))?;
    Ok(NIL)
}

/// Reject metadata which cannot fit even if every worker result is omitted.
pub(crate) fn check_batch_payload(
    targets: &[&str],
    ids: &[String],
    guidance: Option<&str>,
) -> Result<(), &'static str> {
    let worst = mandatory(targets, ids, guidance.map(|message| json!(message)));
    let bytes = crate::js_json_utf16::decode(worst.to_string()).len();
    fits(f64::from(u32::try_from(bytes).unwrap_or(u32::MAX)))
}

fn mandatory<T: serde::Serialize>(targets: &[T], ids: impl serde::Serialize, guidance: Option<Value>) -> Value {
    let mut worst = json!({
        "workers":targets.iter().map(|target| json!({"target":target,"status":"cancelled"})).collect::<Vec<_>>(),
        "coverage":{"completed":0,"failed":ids,"pending":ids,"deficit":ids},
        "results":[],"omitted":targets,
    });
    if let Some(guidance) = guidance {
        set(&mut worst, "guidance", guidance);
    }
    set(&mut worst, "timed_out", json!(false));
    set(&mut worst, "interrupted", json!(true));
    set(&mut worst, "cancelled", json!(true));
    worst
}

fn fits(bytes: f64) -> Result<(), &'static str> {
    if bytes > LIMIT {
        return Err("batch addresses and item ids exceed the 48 KiB payload budget; shorten ids or split the batch");
    }
    Ok(())
}
