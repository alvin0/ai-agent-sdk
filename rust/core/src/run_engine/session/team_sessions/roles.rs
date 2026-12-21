//! Retain validated role descriptions and tool restrictions with the roster.
use crate::{run_engine::session::managed_request::Context, team::managed_prompt::Tools};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    memory: Option<Mode>,
    name: String,
    description: String,
    when_to_use: Option<String>,
    instructions: Option<String>,
    tools: Option<BTreeSet<String>>,
    context: Option<Context>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    On,
    Off,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RoleId(usize);

#[derive(Default, Deserialize)]
#[serde(try_from = "Vec<Definition>")]
pub(super) struct Roles {
    definitions: Vec<Definition>,
    names: BTreeMap<String, RoleId>,
}

#[derive(Debug)]
pub(super) enum Invalid {
    Duplicate,
    NoRoles,
    Unknown(String),
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Duplicate => out.write_str(DUPLICATE_ROLE),
            Self::NoRoles => out.write_str("this managed team declares no roles, so spawn_agent takes no role"),
            Self::Unknown(message) => out.write_str(message),
        }
    }
}

impl TryFrom<Vec<Definition>> for Roles {
    type Error = Invalid;

    fn try_from(definitions: Vec<Definition>) -> Result<Self, Invalid> {
        let mut names = BTreeMap::new();
        for (index, role) in definitions.iter().enumerate() {
            if names.insert(role.name.clone(), RoleId(index)).is_some() {
                return Err(Invalid::Duplicate);
            }
        }
        Ok(Self { definitions, names })
    }
}

pub(super) struct Role<'a>(&'a Definition);

impl Roles {
    pub(super) fn resolve(&self, name: Option<&str>) -> Result<Option<RoleId>, Invalid> {
        let Some(name) = name else {
            return Ok(None);
        };
        if self.names.is_empty() {
            return Err(Invalid::NoRoles);
        }
        self.names.get(name).copied().map(Some).ok_or_else(|| {
            let names = self
                .definitions
                .iter()
                .map(|role| role.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Invalid::Unknown(format!("unknown worker role '{name}'; declared roles are {names}"))
        })
    }

    pub(super) fn get(&self, id: RoleId) -> Option<Role<'_>> {
        self.definitions.get(id.0).map(Role)
    }

    pub(super) fn schema_fields(&self) -> Value {
        if self.definitions.is_empty() {
            return json!({});
        }
        let mut names = Vec::with_capacity(self.definitions.len());
        let mut description = String::from("Which kind of worker this is.");
        for role in &self.definitions {
            names.push(role.name.as_str());
            let _ = write!(description, "\n- {}: {}", role.name, role.description);
            if let Some(context) = role.context {
                let context = match context {
                    Context::Fresh => "fresh",
                    Context::Fork => "fork",
                };
                let _ = write!(description, " Context: {context}.");
            }
            if let Some(when) = &role.when_to_use {
                let _ = write!(description, " Use when: {when}");
            }
        }
        json!({"role":{"type":"string","enum":names,"description":description}})
    }
}

impl Role<'_> {
    pub(super) fn memory(&self) -> bool {
        !matches!(self.0.memory, Some(Mode::Off))
    }
    pub(super) fn instructions(&self) -> (&str, &str) {
        (
            &self.0.name,
            self.0.instructions.as_deref().unwrap_or(&self.0.description),
        )
    }

    pub(super) fn context(&self) -> Option<Context> {
        self.0.context
    }

    pub(super) fn allows_tool(&self, name: &str) -> bool {
        self.0.tools.as_ref().is_none_or(|allow| allow.contains(name))
    }

    pub(super) fn restricted(&self) -> bool {
        self.0.tools.is_some()
    }

    pub(super) fn access(&self, requested: Tools) -> Tools {
        if self.restricted() && matches!(requested, Tools::Full) {
            return Tools::Reporting;
        }
        requested
    }
}

const DUPLICATE_ROLE: &str = "managed agent roles contain a duplicate name";

/// Check role errors before opening the lead session. All decisions here
/// see the same option values, including explicit undefined and aliases.
pub(in crate::run_engine::session) fn admit_team<T>(
    input: &crate::entry_snapshot::Snapshot<T>,
    root: &crate::entry_snapshot::Node,
) -> Result<Value, crate::io::bridge::policy::Fault> {
    use crate::io::bridge::policy::Fault;

    if let Some(rows) = input.resolve(root.get("roles")) {
        let mut names = BTreeSet::new();
        let mut duplicate = false;
        for role in rows.items().filter_map(|v| input.resolve(v)) {
            if let Some(value) = role.get("context") {
                crate::team::check_context(value).map_err(|message| Fault::new("TypeError", message))?;
            }
            duplicate |= !names.insert(role.get("name").and_then(Value::as_str));
        }
        if duplicate {
            return Err(Fault::new("Error", DUPLICATE_ROLE));
        }
    }
    let positive = |key, max| {
        root.get(key)
            .is_none_or(|v| v.as_u64().is_some_and(|n| (1..=max).contains(&n)))
    };
    let callback = |key| {
        root.get(key)
            .is_none_or(|v| v.get("callable").is_some_and(|c| c == true))
    };
    if !positive("maxRetainedWorkers", 9_007_199_254_740_991)
        || !positive("maxPendingInputs", 9_007_199_254_740_991)
        || !positive("workerTimeoutMs", i32::MAX as u64)
        || !positive("observerTimeoutMs", i32::MAX as u64)
        || !callback("workerFactory")
        || !callback("workerSessionOptionsFactory")
        || !callback("onWorkerEvent")
        || root
            .get("modelToolSurface")
            .is_some_and(|v| v != "lean" && v != "legacy")
        || root.get("inheritLeadTools").is_some_and(|v| !v.is_boolean())
    {
        return Err(Fault::new("TypeError", "Invalid managed team configuration"));
    }
    let factory = root.get("workerFactory").is_some() || root.get("workerSessionOptionsFactory").is_some();
    let template = root.get("workerTemplate").is_some();
    let worker = input.resolve(root.get("workerSessionOptions"));
    let strip = !template && root.get("inheritLeadTools").is_some_and(|v| v == false);
    let inherit =
        !strip && !factory && !template && worker.is_none_or(|w| w.get("tools").is_none() && w.get("skills").is_none());
    let create = !factory
        && (template
            || strip
            || worker.is_some()
            || root.get("leadSessionOptions").is_some()
            || root.get("lifecycleHooks").is_some());
    let observer_ms = root.get("observerTimeoutMs").and_then(Value::as_u64).unwrap_or(1_000);
    Ok(json!({
        "workerUsesLeadTools": inherit,
        "stripInherited": strip,
        "create": create,
        "hasSetup": factory,
        "observation": { "maxEvents":100_000,"maxBytes":16_777_216,"timeoutMs":observer_ms },
    }))
}

#[cfg(test)]
mod tests {
    use super::{Context, Roles, Tools};

    #[test]
    fn keeps_schema_order_and_intersects_the_workers_actual_tool_catalog() -> Result<(), Box<dyn std::error::Error>> {
        let roles: Roles = serde_json::from_str(
            r#"[
            {"name":"reviewer","description":"Verify the results.","tools":["read_file","absent"],"context":"fresh"},
            {"name":"author","description":"Make a change.","whenToUse":"After approval"}
        ]"#,
        )?;
        let id = roles
            .resolve(Some("reviewer"))
            .map_err(|error| error.to_string())?
            .ok_or("missing role")?;
        let role = roles.get(id).ok_or("missing role description")?;
        assert!(matches!(role.context(), Some(Context::Fresh)));
        assert!(matches!(role.access(Tools::Full), Tools::Reporting));
        assert!(matches!(role.access(Tools::Disabled), Tools::Disabled));
        assert_eq!(role.instructions(), ("reviewer", "Verify the results."));
        let actual = ["read_file", "modify_file"]
            .into_iter()
            .filter(|name| role.allows_tool(name))
            .collect::<Vec<_>>();
        assert_eq!(actual, ["read_file"]);
        assert_eq!(
            roles.schema_fields().pointer("/role/enum"),
            Some(&serde_json::json!(["reviewer", "author"])),
        );
        Ok(())
    }
}
