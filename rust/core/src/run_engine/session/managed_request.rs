//! Validate managed public spawn data before it can reserve a worker slot.
use crate::{
    interop::normalize_write_scope,
    js_json_utf16::{from_units, text_size, units},
    provider_http::policy::js_trim,
    team::validate_member_name,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
/// Starting history for a delegated task.
pub enum Context {
    #[default]
    /// Start without earlier turns. This is the default.
    Fresh,
    /// Carry the lead's available context into the worker.
    Fork,
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub(super) task: u64,
    pub(super) specialty: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SpawnRequest {
    // Only a host may assign an identity. The model request schema does not expose this field.
    #[serde(skip)]
    pub(super) conversation_id: Option<String>,
    fork: Option<Fork>,
    pub(super) name: Option<String>,
    task: String,
    specialty: Option<String>,
    pub(super) context: Option<Context>,
    pub(super) role: Option<String>,
    depends_on: Option<Vec<String>>,
    writes: Option<Vec<String>>,
}

/// A validated request after defaults, role constraints and dependency checks.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    /// Assigned worker address, unique within this team.
    pub name: String,
    /// The task sent to this worker.
    pub task: String,
    /// Optional focus supplied by the lead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub specialty: Option<String>,
    /// History selection after role resolution. Fresh by default.
    pub context: Context,
    /// Named role when one was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Earlier assignments required by this task. Empty by default.
    pub depends_on: Vec<String>,
    /// Declared write scopes after normalization. Empty by default.
    pub writes: Vec<String>,
}

#[derive(Debug)]
pub(super) enum Invalid {
    Name(String),
    Task(String),
    Specialty(String),
    Role(String),
    Dependency(String),
    WriteScope(String),
}

/// Select what the worker receives from the lead when shared memory is enabled.
/// Omit to use the worker context. Cannot be combined with an explicit context.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fork {
    /// Carry over the lead's available context.
    All,
    /// Begin a fresh conversation.
    None,
    /// Share only team memory. Rejected if the role forbids memory or requires full context.
    Memory,
}
impl SpawnRequest {
    pub(super) fn resident(task: super::team_sessions::resident::Task) -> Self {
        Self {
            conversation_id: task.conversation_id,
            fork: task.fork,
            name: Some(task.name),
            task: task.task,
            context: task.context,
            specialty: task.specialty,
            role: task.role,
            depends_on: Some(task.depends_on),
            writes: Some(task.writes),
        }
    }

    pub(super) fn select_fork(&mut self, enabled: bool, allowed: bool, forced: Option<Context>) -> Result<(), String> {
        let Some(fork) = self.fork.take() else { return Ok(()) };
        if !enabled || self.context.is_some() {
            return Err("fork requires team memory and cannot be combined with context".into());
        }
        self.context = Some(match fork {
            Fork::All => Context::Fork,
            Fork::None => Context::Fresh,
            Fork::Memory if allowed && !matches!(forced, Some(Context::Fork)) => Context::Fresh,
            Fork::Memory => return Err("worker role does not permit a memory fork".into()),
        });
        Ok(())
    }

    pub(super) fn public(value: Value) -> Result<Self, String> {
        if let Some(name) = value.get("name").filter(|v| !v.is_null()) {
            let name = model_text(name, "managed agent name")?;
            validate_member_name(name, "managed agent name").map_err(|error| error.message)?;
        }
        model_text(value.get("task").unwrap_or(&Value::Null), "worker task")?;
        if let Some(text) = value.get("specialty") {
            model_text(text, "worker specialty")?;
        }
        if let Some(context) = value.get("context").filter(|v| !v.is_null()) {
            crate::team::check_context(context)?;
        }
        if let Some(role) = value.get("role") {
            model_text(role, "worker role")?;
        }
        for (key, label) in [("dependsOn", "managed agent name"), ("writes", "worker write scope")] {
            let Some(list) = value.get(key).filter(|v| !v.is_null()) else {
                continue;
            };
            let entries = list.as_array().ok_or_else(|| format!("{key} must be an array"))?;
            for entry in entries {
                model_text(entry, label)?;
            }
        }
        serde_json::from_value(value).map_err(|error| error.to_string())
    }

    pub(super) fn model(value: Value) -> Result<Self, String> {
        let fields = value.as_object().ok_or("spawn_agent arguments must be an object")?;
        if fields.keys().any(|key| {
            !matches!(
                key.as_str(),
                "task" | "name" | "specialty" | "role" | "context" | "fork" | "dependsOn" | "writes"
            )
        }) {
            return Err("spawn_agent arguments contain unknown fields".into());
        }
        model_text(fields.get("task").unwrap_or(&Value::Null), "worker task")?;
        for (key, label) in [
            ("name", "managed agent name"),
            ("specialty", "worker specialty"),
            ("role", "worker role"),
        ] {
            let Some(value) = fields.get(key) else { continue };
            let value = model_text(value, label)?;
            if key == "name" {
                validate_member_name(value, label).map_err(|error| error.message)?;
            }
        }
        if fields
            .get("context")
            .is_some_and(|value| !matches!(value.as_str(), Some("fresh" | "fork")))
        {
            return Err("worker context must be 'fresh' or 'fork'".into());
        }
        for key in ["dependsOn", "writes"] {
            let Some(array) = fields.get(key) else { continue };
            let entries = array
                .as_array()
                .ok_or_else(|| format!("{key} must be an array of strings"))?;
            let label = format!("{key} entry");
            for value in entries {
                model_text(value, &label)?;
            }
        }
        serde_json::from_value(value).map_err(|error| error.to_string())
    }

    pub(super) fn resolve(
        self,
        name: String,
        (default_context, role_context): (Context, Option<Context>),
        limits: Limits,
    ) -> Result<Resolved, Invalid> {
        validate_member_name(&name, "managed agent name").map_err(|fault| Invalid::Name(fault.message))?;
        check_text(&self.task, "worker task", limits.task).map_err(Invalid::Task)?;
        if let Some(specialty) = &self.specialty {
            check_text(specialty, "worker specialty", limits.specialty).map_err(Invalid::Specialty)?;
        }
        if let Some(role) = &self.role {
            check_text(role, "worker role", u64::MAX).map_err(Invalid::Role)?;
        }
        let depends_on = self.depends_on.unwrap_or_default();
        for dependency in &depends_on {
            validate_member_name(dependency, "managed agent name")
                .map_err(|fault| Invalid::Dependency(fault.message))?;
        }
        let writes = self
            .writes
            .unwrap_or_default()
            .into_iter()
            .map(|path| normalize_path(&path))
            .collect::<Result<_, _>>()?;
        Ok(Resolved {
            name,
            task: self.task,
            specialty: self.specialty,
            context: role_context.or(self.context).unwrap_or(default_context),
            role: self.role,
            depends_on: unique(depends_on),
            writes: unique(writes),
        })
    }
}

fn model_text<'a>(value: &'a Value, label: &str) -> Result<&'a str, String> {
    value
        .as_str()
        .filter(|text| !js_trim(text).is_empty())
        .ok_or_else(|| format!("{label} must be a non-empty string"))
}

fn unique(values: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::with_capacity(values.len());
    values.into_iter().filter(|item| seen.insert(item.clone())).collect()
}

fn check_text(text: &str, label: &str, limit: u64) -> Result<(), String> {
    if js_trim(text).is_empty() {
        return Err(format!("{label} must be a non-empty string"));
    }
    if u64::try_from(text_size(text).1).unwrap_or(u64::MAX) > limit {
        return Err(format!("{label} exceeds the {limit}-byte limit"));
    }
    Ok(())
}

fn normalize_path(path: &str) -> Result<String, Invalid> {
    let path = js_trim(path);
    if path.is_empty() {
        return Err(Invalid::WriteScope(
            "worker write scope must be a non-empty string".into(),
        ));
    }
    normalize_write_scope(&units(path))
        .map(from_units)
        .map_err(|error| Invalid::WriteScope(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{Context, Limits, SpawnRequest};
    use crate::run_engine::wire::decode;

    #[test]
    fn resolves_ordered_unique_scopes_without_changing_the_task() -> Result<(), String> {
        let request: SpawnRequest = decode(
            r#"{
            "name":"worker","task":"  do work ",
            "dependsOn":["alpha","beta","alpha"],
            "writes":[" folder\\next ", "folder/./next", "logs/../run.log"],
            "context":"fresh"
        }"#,
        )
        .map_err(|error| error.to_string())?;
        let name = request.name.clone().ok_or("expected name")?;
        let resolved = request
            .resolve(
                name,
                (Context::Fresh, Some(Context::Fork)),
                Limits {
                    task: 32,
                    specialty: 32,
                },
            )
            .map_err(|error| format!("{error:?}"))?;
        assert_eq!(resolved.depends_on, ["alpha", "beta"]);
        assert_eq!(resolved.writes, ["folder/next", "run.log"]);
        assert_eq!(resolved.task, "  do work ");
        assert!(matches!(resolved.context, Context::Fork));
        Ok(())
    }
}
