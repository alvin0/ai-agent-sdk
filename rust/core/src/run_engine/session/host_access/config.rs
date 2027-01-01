use super::{Deserialize, Value, json, leases};
use crate::run_engine::agent::options::CompactionSource;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session) struct Profile {
    mode: String,
    #[serde(default)]
    limits: RunLimits,
    managed: bool,
    broker: bool,
    #[serde(default)]
    trace: bool,
    #[serde(default)]
    registry_array: bool,
    skills: usize,
    added_skills: Option<usize>,
    team: bool,
    code: bool,
    #[serde(default)]
    disable_code: bool,
    session_code: bool,
    additional: bool,
    array: bool,
    #[serde(default)]
    turns: Value,
    #[serde(default)]
    calls: Value,
    override_policy: bool,
    #[serde(default)]
    default_disabled: bool,
    disabled: bool,
    observation: bool,
    noop: bool,
    retained: bool,
    native: usize,
    role: Option<String>,
    agent_type: Option<String>,
    name: Option<String>,
    agent: String,
    instructions: usize,
    max_events: Option<f64>,
    max_bytes: Option<f64>,
    observer_timeout: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RunLimits {
    parallel: Option<u64>,
    finalize: Option<u8>,
    total: Value,
    turn: Value,
    tool: Value,
    model: Value,
    spill: bool,
    overflow: Option<String>,
}

impl RunLimits {
    fn resolve(&self, profile: &Profile, lead: bool) -> Value {
        let mut result = serde_json::Map::new();
        result.insert(
            "maxParallel".into(),
            self.parallel
                .unwrap_or(crate::run_engine::agent::DEFAULT_PARALLEL)
                .into(),
        );
        result.insert("useToolScheduler".into(), Value::Bool(true));
        result.insert(
            "spillToolOutput".into(),
            Value::Bool(
                crate::tool::errors::ToolOutputOverflowPolicy::resolve(self.overflow.as_deref()).uses_store(self.spill),
            ),
        );
        if profile.mode != "basic" {
            result.insert(
                "finalizeSteps".into(),
                self.finalize
                    .unwrap_or_else(|| super::super::worker_config::default_finalize_steps(lead))
                    .into(),
            );
        }
        for (key, value) in [
            ("maxTurns", &profile.turns),
            ("maxToolCalls", &profile.calls),
            ("maxTotalTokens", &self.total),
            ("maxTurnDurationMs", &self.turn),
            ("maxToolDuration", &self.tool),
            ("modelTimeout", &self.model),
        ] {
            if value.is_number() {
                result.insert(key.into(), value.clone());
            }
        }
        Value::Object(result)
    }
}

use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bindings {
    instructions: &'static str,
    program_source: &'static str,
    stream_identity: &'static str,
    trailing_schemas: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session) struct Resolved<'a> {
    bindings: Bindings,
    execution: Value,
    system: super::Source,
    supplied: super::Source,
    restricted_source: &'static str,
    opening: &'static str,
    mode: String,
    broker: bool,
    interactive: bool,
    self_check: bool,
    pub(in crate::run_engine::session) skills: bool,
    catalog: &'static str,
    compaction: CompactionSource,
    refresh: &'static str,
    retained: bool,
    observed: bool,
    has_native_tools: bool,
    worker: Option<crate::run_engine::lifecycle_hooks::session::Worker>,
    instruction_id: Option<&'a str>,
    notification: Option<&'a String>,
    busy: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    skill_controls: Option<bool>,
    surface: Surface,
    retention_source: &'static str,
    max_events: f64,
    max_bytes: f64,
    observer_timeout: f64,
}

#[derive(Serialize)]
pub(in crate::run_engine::session) struct Open<'a> {
    pub profile: Resolved<'a>,
    pub(super) attachment: Attached,
    pub team: Option<Value>,
    #[serde(rename = "projectTeam", skip_serializing_if = "Option::is_none")]
    pub project_team: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed: Option<Value>,
}

impl Profile {
    pub(super) fn managed(&self) -> Value {
        let broker = self.mode != "basic" && self.broker;
        let mut bindings = self.bindings(broker);
        bindings.instructions = "team";
        let skills = self.skills > 0 || self.added_skills.unwrap_or_default() > 0;
        if self.additional && !self.registry_array {
            bindings.program_source = "managed";
        }
        let mut keys = json!(bindings);
        if skills && let Some(tail) = keys.get_mut("trailingSchemas") {
            *tail =
                json!({"after":bindings.trailing_schemas, "skills":crate::skill::tool_names::SKILL_TOOL_NAMES.len()});
        }
        json!({"bindings":keys,"catalog":"effective","worker":null,"notification":null,
          "system":super::System{team:true,supplied:false,managed:true,skills:true,forced:false}.resolve()})
    }
    fn bindings(&self, broker: bool) -> Bindings {
        let registry = match (self.additional && !self.registry_array, self.managed) {
            (false, _) => "static",
            (_, true) => "managed",
            _ => "live",
        };
        Bindings {
            instructions: if self.managed { "team" } else { "invocation" },
            program_source: registry,

            stream_identity: if self.trace { "provided" } else { "fresh" },
            trailing_schemas: self.native.saturating_add(
                usize::from(self.mode != "basic")
                    + usize::from(broker)
                    + usize::from(self.limits.spill)
                    + usize::from(self.code && !self.disable_code),
            ),
        }
    }

    fn worker(&self) -> Option<crate::run_engine::lifecycle_hooks::session::Worker> {
        crate::run_engine::lifecycle_hooks::session::Worker::attached(
            self.role.as_deref() == Some("peer"),
            &self.agent,
            self.agent_type.as_deref(),
            None,
        )
    }

    fn compaction(&self) -> CompactionSource {
        crate::run_engine::agent::options::Compaction {
            default_enabled: !self.default_disabled,
            enabled: self.override_policy.then_some(!self.disabled),
        }
        .source()
    }

    pub(in crate::run_engine::session) fn resolve(&self) -> Resolved<'_> {
        self.resolve_for(false)
    }

    pub(super) fn resolve_for(&self, lead: bool) -> Resolved<'_> {
        let broker = self.mode != "basic" && self.broker;
        let skills = self.skills > 0 || self.added_skills.unwrap_or_default() > 0;
        let catalog = if (self.code && !self.disable_code)
            || self.session_code
            || self.team
            || skills
            || (self.additional && !self.array)
        {
            "effective"
        } else if self.array {
            "extended"
        } else {
            "definition"
        };
        let forced = self.turns != "auto" || self.calls != "auto";
        Resolved {
            bindings: self.bindings(broker),
            execution: self.limits.resolve(self, lead),
            system: super::System {
                team: self.team,
                supplied: false,
                managed: self.managed,
                skills: true,
                forced,
            }
            .resolve(),
            supplied: super::System {
                team: self.team,
                supplied: true,
                managed: self.managed,
                skills: true,
                forced,
            }
            .resolve(),
            restricted_source: "definition",
            opening: leases::stream_open([true, self.observation, self.noop]),
            mode: format!("{}{}", u8::from(broker), self.mode),
            broker,
            interactive: self.mode == "deep-human-in-loop",
            self_check: self.mode != "basic",
            skills,
            catalog,
            compaction: self.compaction(),
            refresh: if forced { "forced" } else { "render" },
            retained: self.retained,
            observed: self.observation && !self.noop,
            has_native_tools: self.native > 0,
            worker: self.worker(),
            instruction_id: crate::run_engine::session::lifecycle::instruction_id(&self.agent, self.instructions),
            notification: (self.team && !self.managed).then(|| self.name.as_ref().unwrap_or(&self.agent)),
            skill_controls: skills.then_some(true),
            surface: Surface::new(self.mode != "basic", broker),
            retention_source: if self.retained { "attached" } else { "options" },
            busy: json!({"kind":"Error","message":crate::agent_definition::busy_message(&self.agent,"run")}),
            max_events: self.max_events.unwrap_or(100_000.0),
            max_bytes: self.max_bytes.unwrap_or(16_777_216.0),
            observer_timeout: self
                .observer_timeout
                .unwrap_or(f64::from(crate::run_engine::agent::Event::DEFAULT_OBSERVER_MS)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Attachment {
    history: bool,
    memory: bool,
    history_exposed: bool,
    memory_exposed: bool,
    shared_history: bool,
    memory_instance: bool,
    memory_identity: bool,
    retention: bool,
    restored: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Attached {
    history: &'static str,
    memory: &'static str,
    history_source: &'static str,
    memory_source: &'static str,
}

impl Attachment {
    pub(super) fn resolve(&self) -> Attached {
        let shared_memory = self.memory_instance && self.memory_identity;
        // The session took the objective of a supplied history when it was created.
        let memory = self.memory || self.memory_exposed || self.history;
        let history =
            leases::history_attachment([self.shared_history, self.history_exposed, self.history, self.retention]);
        let source = |shared: bool, exposed: bool| match (self.restored, shared, exposed) {
            (true, _, _) => "restored",
            (_, false, true) => "owner",
            _ => "empty",
        };
        Attached {
            history,
            memory: leases::memory_lease([memory, shared_memory]),
            history_source: source(self.shared_history, self.history || self.history_exposed),
            memory_source: source(shared_memory, memory),
        }
    }
}

/// The callable and native segments are host arrays of variable length.
/// The runtime insertion point is the boundary after the named segment.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Surface {
    schemas: Vec<&'static str>,
    runtime_after: &'static str,
    trailing: usize,
    model: [&'static str; 2],
    program: [&'static str; 3],
    question: [&'static str; 2],
}
impl Surface {
    fn new(check: bool, broker: bool) -> Self {
        let mut schemas = vec!["callable"];
        if check {
            schemas.push("selfCheck");
        }
        if broker {
            schemas.push("clarification");
        }
        Self {
            trailing: schemas.len() - 1,
            schemas,
            runtime_after: "callable",
            model: ["schemas", "native"],
            program: ["chosen", "controls", "native"],
            question: ["chosen", "question"],
        }
    }
}

pub(in crate::run_engine::session) fn plain_worker_layout(mode: Option<&str>) -> bool {
    let layout = Surface::new(mode != Some("basic"), false);
    layout.schemas == ["callable"] && layout.runtime_after == "callable" && layout.model == ["schemas", "native"]
}
