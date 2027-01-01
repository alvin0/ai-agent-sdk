use crate::{
    accounting::is_safe_integer,
    io::{
        AbortSignal, Host,
        bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault},
    },
    skill_activation::{ActivationTransition, skill_activation_transition},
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
    let lookup = Lookup {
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
    }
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

    async fn ensure_discovered(&self) -> Result<(), Value> {
        if self.effect("discovered").await? != true && self.effect("needsDiscovery").await? == true {
            self.effect("discover").await?;
        }
        Ok(())
    }

    async fn load(&self) -> PolicyResult {
        self.effect("assertSignal").await?;
        self.ensure_discovered().await?;
        match self.effect("entry").await?.as_str() {
            Some("direct") => self.effect("direct").await,
            Some("runtime") => {
                if self.effect("loadRuntime").await? == true {
                    self.effect("resolveRuntime").await?;
                }
                Ok(Value::Null)
            }
            _ => self.effect("loadLegacy").await,
        }
    }

    async fn activate(&self) -> PolicyResult {
        self.ensure_discovered().await?;
        self.effect("select").await?;
        let loaded = self.effect("loadSkill").await? == true;
        let matches = loaded && self.effect("sameRevision").await? == true;
        match skill_activation_transition(loaded, matches) {
            ActivationTransition::Unavailable => Ok(Value::Null),
            ActivationTransition::Changed => Err(policy_fault(
                "Error",
                format!(
                    "skill '{}' changed while its instructions were loading; load it again",
                    self.id,
                ),
            )),
            ActivationTransition::Activate => self.effect("activate").await,
        }
    }

    async fn read(&self) -> PolicyResult {
        self.effect("assertSignal").await?;
        self.effect("validatePath").await?;
        if self.effect("isActivated").await? != true {
            return Err(policy_fault(
                "Error",
                format!("skill '{}' must be activated before reading resources", self.id),
            ));
        }
        let information = self.effect("resourceEntry").await?;
        if get(&information, "hasDirect") != true
            && (get(&information, "hasManifest") != true || get(&information, "hasLegacyReader") != true)
        {
            self.effect("loadSkill").await?;
        }
        if let Some(id) = self.effect("loadedId").await?.as_str()
            && id != self.id
        {
            return Err(policy_fault(
                "TypeError",
                format!("loaded skill '{id}' does not match '{}'", self.id),
            ));
        }
        if self.effect("advertised").await? != true {
            return Ok(Value::Null);
        }
        if self.effect("embedded").await? == true {
            return Ok(Value::Null);
        }
        if get(&information, "runtime") == true {
            if get(&information, "hasRuntimeReader") == true {
                self.effect("readRuntime").await?;
            }
            return Ok(Value::Null);
        }
        self.effect("readLegacy").await
    }

    async fn restore(&self) -> PolicyResult {
        self.effect("assertSignal").await?;
        if self.effect("referenceOwner").await? != true {
            return self.effect("invalidReference").await;
        }
        if self.effect("loadReference").await? != true {
            return self.effect("unavailableReference").await;
        }
        self.effect("resolveReference").await?;
        if self.effect("sameResource").await? != true {
            return self.effect("unavailableReference").await;
        }
        self.effect("publishReference").await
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
        let mut seen = HashSet::new();
        for id in ids {
            host("validateId", id.clone())?;
            if !seen.insert(id.as_str().unwrap_or_default()) {
                return Err(policy_fault(
                    "TypeError",
                    format!("duplicate allowed skill '{}'", id.as_str().unwrap_or_default()),
                ));
            }
        }
    }
    host("installAllowlist", Value::Null)?;
    install_direct((max_count, max_bytes), options, host)?;
    Ok(json!([max_count, max_bytes]))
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

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}
