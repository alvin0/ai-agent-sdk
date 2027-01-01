use super::flow::{Action, Kind, Port, Resource};
use crate::{
    accounting::is_safe_integer,
    io::{
        AbortSignal, Host,
        bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault},
    },
    skills::{CatalogDecision, SkillCatalogAdmission},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize)]
pub struct Request {
    operation: String,
    #[serde(default)]
    id: String,
}

pub async fn run(host: &impl Host, request: Request, signal: &AbortSignal) -> PolicyResult {
    let mut lookup = Lookup {
        host,
        signal,
        id: &request.id,
    };
    match request.operation.as_str() {
        "load" => lookup.load().await,
        "activate" => lookup.activate().await,
        "read" => lookup.read().await,
        "restore" => lookup.restore().await,
        _ => Err(policy_fault("TypeError", "Unknown skill catalog operation")),
    }?;
    Ok(Value::Null)
}

struct Lookup<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
    id: &'a str,
}

impl<H: Host> Lookup<'_, H> {
    async fn effect(&self, name: &str) -> PolicyResult {
        self.host
            .call(name, Value::Null, self.signal)
            .await
            .map_err(callback_error)
    }
}
impl<H: Host> Port for Lookup<'_, H> {
    type Error = Value;
    fn id(&self) -> &str {
        self.id
    }
    fn fault(&self, class: &'static str, message: String) -> Value {
        policy_fault(class, message)
    }
    async fn step(&mut self, action: Action) -> Result<bool, Value> {
        let name = match action {
            Action::CheckSignal => "assertSignal",
            Action::Discovered => "discovered",
            Action::NeedsDiscovery => "needsDiscovery",
            Action::Discover => "discover",
            Action::Direct => "direct",
            Action::LoadPlugin => "loadRuntime",
            Action::ResolvePlugin => "resolveRuntime",
            Action::LoadLegacy => "loadLegacy",
            Action::Select => "select",
            Action::SameRevision => "sameRevision",
            Action::Activate => "activate",
            Action::ValidatePath => "validatePath",
            Action::Active => "isActivated",
            Action::Advertised => "advertised",
            Action::Embedded => "embedded",
            Action::ReadPlugin => "readRuntime",
            Action::ReadLegacy => "readLegacy",
            Action::ReferenceOwner => "referenceOwner",
            Action::Invalid => "invalidReference",
            Action::Unavailable => "unavailableReference",
            Action::LoadReference => "loadReference",
            Action::ResolveReference => "resolveReference",
            Action::SameResource => "sameResource",
            Action::Publish => "publishReference",
        };
        Ok(self.effect(name).await? == true)
    }
    async fn entry(&mut self) -> Result<Kind, Value> {
        Ok(match self.effect("entry").await?.as_str() {
            Some("direct") => Kind::Direct,
            Some("runtime") => Kind::Plugin,
            _ => Kind::Legacy,
        })
    }
    async fn resource(&mut self) -> Result<Resource, Value> {
        serde_json::from_value(self.effect("resourceEntry").await?)
            .map_err(|error| policy_fault("TypeError", error.to_string()))
    }
    async fn loaded_id(&mut self) -> Result<Option<String>, Value> {
        Ok(self.effect("loadedId").await?.as_str().map(String::from))
    }
    async fn load_selected(&mut self) -> Result<bool, Value> {
        Ok(self.effect("loadSkill").await? == true)
    }
}

pub(super) const MAX_ENTRIES: u32 = 1024;
pub(super) const MAX_BYTES: u32 = 4_194_304;

pub(super) fn install(options: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let max_count = limit(host, "maxSkills", f64::from(MAX_ENTRIES))?;
    let max_bytes = limit(host, "maxCatalogBytes", f64::from(MAX_BYTES))?;
    host("captureSources", Value::Null)?;
    let allowlist = host("allowlist", Value::Null)?;
    if let Some(ids) = allowlist.as_array() {
        let mut allowed = Allowed::default();
        for id in ids {
            host("validateId", id.clone())?;
            allowed
                .insert(id.as_str().unwrap_or_default())
                .map_err(|message| policy_fault("TypeError", message))?;
        }
    }
    host("installAllowlist", Value::Null)?;
    install_direct((max_count, max_bytes), options, host)?;
    Ok(json!([max_count, max_bytes]))
}

#[derive(Default)]
pub(super) struct Allowed<'a>(HashSet<&'a str>);
impl<'a> Allowed<'a> {
    pub(super) fn insert(&mut self, id: &'a str) -> Result<(), String> {
        if !self.0.insert(id) {
            return Err(format!("duplicate allowed skill '{id}'"));
        }
        Ok(())
    }
}

fn limit(host: &mut PolicyEffect<'_>, name: &str, default: f64) -> Result<f64, Value> {
    let value = host(name, Value::Null)?;
    if value.is_null() {
        return Ok(default);
    }
    catalog_limit(name, value.as_f64())
}

pub(super) fn catalog_limit(name: &str, value: Option<f64>) -> Result<f64, Value> {
    value
        .filter(|number| is_safe_integer(*number) && *number > 0.0)
        .ok_or_else(|| {
            policy_fault(
                "RangeError",
                format!("skill catalog {name} must be a positive safe integer"),
            )
        })
}

fn install_direct(limits: (f64, f64), _: &Value, host: &mut PolicyEffect<'_>) -> Result<(), Value> {
    let (max_count, max_bytes) = limits;
    let rows = host("sourceRows", Value::Null)?;
    let mut admission = SkillCatalogAdmission::new(max_count, max_bytes, true);
    for (index, enabled) in rows.as_array().into_iter().flatten().enumerate() {
        if *enabled != true {
            continue;
        }
        let slot = json!(index);
        let bytes = host("bytes", slot.clone())?.as_f64().unwrap_or_default();
        let position = u32::try_from(index).map_err(|_| policy_fault("RangeError", "Too many skills"))?;
        // Source slots are unique. The host checks live object identities when installing a direct definition.
        let status = admission.commit(position, bytes, false);
        if status != CatalogDecision::Accept {
            return Err(policy_fault("RangeError", admission.limit_message(status)));
        }
        host("install", slot)?;
    }
    host("publish", Value::Null).map(|_| ())
}
