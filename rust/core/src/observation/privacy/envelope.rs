use super::{Described, MAX_BYTES, MAX_STRING, State, TRUNCATED};
use crate::io::bridge::sync_policy::Fault;
use crate::js_json_utf16::truncate;
use crate::observation::{
    string,
    validation::{OPTIONAL_CORRELATION, clock, discriminators, invalid, valid_id},
};
use serde_json::{Value, json};

impl State<'_, '_, '_> {
    pub(super) fn event(&mut self, source: &Value) -> Result<Value, Fault> {
        if !self.describe(source)?.object() {
            return Err(Fault::invalid("observation event must be an object"));
        }
        if self.field(source, "schemaVersion")?.value.as_f64() != Some(1.0) {
            return Err(invalid("schemaVersion"));
        }
        let [name, phase, priority] = self.fields(source, ["name", "phase", "priority"])?;
        discriminators(&name, &phase, &priority)?;
        let [sequence, monotonic] = self.fields(source, ["sequence", "monotonicMs"])?;
        clock(&sequence, &monotonic)?;
        let resource = self.read(source, "resource")?;
        let correlation = self.read(source, "correlation")?;
        if !self.describe(&resource)?.object() || self.field(&resource, "sdkName")?.value != "ai-agent-sdk" {
            return Err(invalid("resource"));
        }
        self.validate_correlation(&correlation)?;
        let occurred_at = self.required(source, "occurredAt", "occurredAt")?;
        if (self.host)("isoDate", json!(occurred_at))? != true {
            return Err(Fault::invalid("observation occurredAt must be UTC ISO 8601"));
        }
        let event_id = json!(self.required(source, "eventId", "eventId")?);
        if !valid_id(&event_id, 32) {
            return Err(invalid("eventId"));
        }
        let sdk_version = self.required(&resource, "sdkVersion", "resource.sdkVersion")?;
        let runtime = self.read(&resource, "runtime")?;
        let runtime_name = (self.host)("toString", runtime)?;
        if !matches!(runtime_name.as_str(), Some("browser" | "edge" | "node" | "unknown")) {
            return Err(invalid("resource runtime"));
        }
        let data_handle = self.read(source, "data")?;
        let data = self.data(&data_handle)?;
        let resource = self.resource(&resource, sdk_version, runtime_name)?;
        let correlation = self.root(&correlation, "correlation")?;
        let mut event = json!({
            "schemaVersion": 1, "eventId": event_id, "sequence": sequence, "name": name, "phase": phase,
            "occurredAt": occurred_at, "monotonicMs": monotonic, "priority": priority,
            "resource": resource, "correlation": correlation, "data": data,
        });
        self.bound_bytes(&mut event)?;
        Ok(event)
    }

    fn validate_correlation(&mut self, source: &Value) -> Result<(), Fault> {
        if !self.describe(source)?.object()
            || !valid_id(&self.field(source, "traceId")?.value, 32)
            || !valid_id(&self.field(source, "spanId")?.value, 16)
        {
            return Err(invalid("correlation"));
        }
        let parent = self.field(source, "parentSpanId")?;
        if parent.kind != "null" && !valid_id(&parent.value, 16) {
            return Err(invalid("parentSpanId"));
        }
        let run_id = self.field(source, "runId")?;
        if run_id.kind != "string" {
            return Err(invalid("runId"));
        }
        let run_id = self.read(source, "runId")?;
        if (self.host)("toString", run_id)?.as_str().is_none_or(str::is_empty) {
            return Err(invalid("runId"));
        }
        for key in OPTIONAL_CORRELATION {
            let field = self.field(source, key)?;
            if field.kind != "undefined" && !nonempty(&field) {
                return Err(invalid(key));
            }
        }
        Ok(())
    }

    fn required(&mut self, source: &Value, key: &str, field: &str) -> Result<String, Fault> {
        let value = self.field(source, key)?;
        if !nonempty(&value) {
            return Err(invalid(field));
        }
        Ok(truncate(string(Some(&value.value)), MAX_STRING))
    }

    fn resource(&mut self, source: &Value, version: String, runtime: Value) -> Result<Value, Fault> {
        let mut resource = serde_json::Map::new();
        resource.insert("sdkName".into(), json!("ai-agent-sdk"));
        resource.insert("sdkVersion".into(), json!(version));
        for key in ["serviceName", "serviceVersion"] {
            if self.field(source, key)?.kind == "string" {
                let second = self.read(source, key)?;
                let text = (self.host)("toString", second)?;
                resource.insert(key.into(), json!(truncate(string(Some(&text)), MAX_STRING)));
            }
        }
        resource.insert("runtime".into(), runtime);
        Ok(Value::Object(resource))
    }

    fn bound_bytes(&mut self, event: &mut Value) -> Result<(), Fault> {
        if self.bytes(event)? <= MAX_BYTES {
            return Ok(());
        }
        self.delivery_stable = false;
        let keys = (self.host)("outputKeys", event.get("data").cloned().unwrap_or_default())?;
        for key in keys.as_array().into_iter().flatten().rev().filter_map(Value::as_str) {
            if self.bytes(event)? <= MAX_BYTES {
                break;
            }
            if key != TRUNCATED
                && let Some(data) = data_fields(event)
            {
                data.shift_remove(key);
            }
        }
        if let Some(data) = data_fields(event) {
            data.insert(TRUNCATED.into(), Value::Bool(true));
        }
        if self.bytes(event)? > MAX_BYTES {
            return Err(Fault::new(
                "RangeError",
                "observation event exceeds the 64 KiB hard limit",
            ));
        }
        Ok(())
    }

    fn bytes(&mut self, event: &Value) -> Result<usize, Fault> {
        let bytes = (self.host)("serializedSize", event.clone())?;
        Ok(bytes
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or_default())
    }
}

pub(super) fn delivery_correlation(event: &Value) -> bool {
    let Some(correlation) = event.get("correlation") else {
        return false;
    };
    valid_correlation(correlation)
}

/// Validate correlation fields shared by delivery and local observation.
pub(super) fn valid_correlation(correlation: &Value) -> bool {
    let id = |key, width| correlation.get(key).is_some_and(|value| valid_id(value, width));
    let nonempty = |value: &Value| value.as_str().is_some_and(|text| !text.is_empty());
    id("traceId", 32)
        && id("spanId", 16)
        && (correlation.get("parentSpanId").is_some_and(Value::is_null) || id("parentSpanId", 16))
        && correlation.get("runId").is_some_and(nonempty)
        && OPTIONAL_CORRELATION
            .iter()
            .all(|key| correlation.get(key).is_none_or(nonempty))
}

fn nonempty(value: &Described) -> bool {
    value.value.as_str().is_some_and(|value| !value.is_empty())
}

fn data_fields(event: &mut Value) -> Option<&mut serde_json::Map<String, Value>> {
    event.get_mut("data").and_then(Value::as_object_mut)
}
