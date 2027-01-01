//! Worker admission uses capability identity facts, never serialized tool or
//! hook bodies. Keep the definition decision next to the access decision.
use super::{Fault, Value, decode, json};
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction};
use crate::team::factory::{Access, Source, access};
use serde::Deserialize;
type Decision = WireAction<&'static str, [(); 0]>;
struct Setup;
impl HostOperation for Setup {
    type Effect = Decision;
    type Output = ();
    type Error = Decision;
    type Receipt = Settlement;
    fn resume(&mut self, result: Settlement) -> HostAction<Decision, (), Decision> {
        let key = match result.kind.as_str() {
            "failed" if result.expired == Some(true) && result.timer => "timer",
            "failed" if result.expired == Some(true) => "timeout",
            "failed" if result.thrown => "rethrow",
            "failed" => "failure",
            "ready" if result.prepared => return HostAction::Effect(Decision::call("ready", [])),
            _ if result.aborted => "abort",
            _ => "lost",
        };
        HostAction::Throw(Decision::Throw { key })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sources {
    factory: bool,
    #[serde(default)]
    options_factory: bool,
    template: bool,
    lead_options: bool,
    common: bool,
    inherit: Option<Value>,
    same: bool,
    frozen: bool,
    code: bool,
    code_name: Option<String>,
    #[serde(default)]
    lead_only_tools: std::collections::BTreeSet<String>,
    skills: Option<usize>,
}

impl Sources {
    fn omit(&self, source: &str) -> &'static [&'static str] {
        let name = self.code_name.as_deref().unwrap_or(crate::code_mode::DEFAULT_TOOL_NAME);
        let access =
            crate::team::surface_model::worker_code_access(true, self.code, self.lead_only_tools.contains(name));
        if source == "lead" && self.code && !access {
            &["experimentalCodeMode"]
        } else {
            &[]
        }
    }

    fn select(&self) -> &'static str {
        match Source::select(self.factory, self.template) {
            Source::Factory => return "factory",
            Source::Template => return "worker",
            Source::Lead => {}
        }
        if !self.lead_options
            && !self.common
            && self.inherit != Some(json!(["boolean", false]))
            && self.same
            && self.frozen
            && !self.code
            && self.skills == Some(0)
        {
            return "template";
        }
        "lead"
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Overlay<'a> {
    source: &'a str,
    inherit: Option<Value>,
    keys: Vec<Option<&'a str>>,
    #[serde(default)]
    overrides: Vec<(&'a str, bool, bool)>,
    overlay: Option<String>,
    compaction_matches: bool,
    tools: bool,
    frozen: bool,
    own_id: bool,
    tool_count: Option<usize>,
}

fn empty_guards() -> Value {
    json!({"interceptors":false,"approvals":false,"unsharedHooks":[]})
}

impl Overlay<'_> {
    fn apply_overrides(&mut self) -> Vec<usize> {
        let mut indices = Vec::new();
        for (i, (key, present, same)) in std::mem::take(&mut self.overrides).into_iter().enumerate() {
            if !present {
                continue;
            }

            indices.push(i);
            self.keys.push(Some(key));
            match key {
                "tools" => self.tools = true,
                "compaction" => self.compaction_matches = same,
                _ => {}
            }
        }
        indices
    }

    fn admit(mut self) -> Value {
        // null and absent factory results both contribute no overrides.
        let layers = match self.overlay.as_deref() {
            Some("null" | "undefined") | None => &["base"][..],
            _ => &["base", "factory"][..],
        };
        let indices = self.apply_overrides();
        let inherit = (self.inherit == Some(json!(["boolean", false]))).then_some(false);
        let access = match access(matches!(self.source, "factory" | "worker"), self.tools, inherit) {
            Access::Own => "own",
            Access::Strip => "strip",
            Access::Inherit => "inherit",
        };
        let reuse = self.source == "template"
            && access == "inherit"
            && self
                .keys
                .iter()
                .all(|key| *key == Some("compaction") && self.compaction_matches);
        let definition = match () {
            () if reuse => "template",
            () if access == "strip" => "strip",
            () if self.tools && self.tool_count != Some(0) => "override",
            () if self.frozen && self.own_id => "reuse",
            () => "clone",
        };
        let patch = match definition {
            "strip" => json!({"tools":[],"nativeTools":[],"skills":[]}),
            "override" => json!({"tools":[]}),
            _ => Value::Null,
        };
        json!({
            "template":reuse.then(||json!({"kind":"template","inheritance":empty_guards()})),
            "configured":"configured","copy":definition=="strip",
            "identity": if self.source=="template" && !reuse {"member"} else {"selected"},
            "layers":layers,"session":["options","hooks","registry"],
            "definition":definition,"access":access,"patch":patch,"indices":indices,
            "omit":if definition=="strip" {&["experimentalCodeMode","skillIds"][..]}else{&[]}})
    }
}

type HookFacts = (bool, Vec<(String, Option<Vec<Value>>)>);

fn foreground(value: &Value) -> bool {
    let value_at = value.get(1);
    match value.get(0).and_then(Value::as_str) {
        Some("null" | "undefined") => true,
        Some("boolean") => value_at == Some(&Value::Bool(false)),
        Some("number") => value_at.is_some_and(|v| v.as_f64() == Some(0.) || v == "NaN"),
        Some("string") => value_at.is_some_and(|v| v == ""),
        Some("bigint") => value_at.is_some_and(|v| v == "0"),
        _ => false,
    }
}

#[derive(Deserialize)]
struct Guards {
    interceptors: Option<usize>,
    approvals: bool,
    #[serde(rename = "sameApprovals")]
    same_approvals: bool,
    #[serde(rename = "sameInterceptors")]
    same_interceptors: bool,
    hooks: Vec<HookFacts>,
}

impl Guards {
    fn missing(self) -> Value {
        let unshared: Vec<_> = self
            .hooks
            .into_iter()
            .filter(|(shared, _)| !shared)
            .flat_map(|(_, events)| events)
            .filter_map(|(name, flags)| {
                flags
                    .as_ref()
                    .is_none_or(|rows| rows.iter().any(foreground))
                    .then_some(name)
            })
            .collect();
        json!({"interceptors":self.interceptors.unwrap_or(0)!=0 && !self.same_interceptors,
            "approvals":self.approvals && !self.same_approvals,"unsharedHooks":unshared})
    }
}

#[derive(Deserialize)]
struct Settlement {
    kind: String,
    expired: Option<bool>,
    prepared: bool,
    thrown: bool,
    aborted: bool,
    timer: bool,
    message: Option<String>,
}
impl Settlement {
    fn result(mut self) -> Value {
        let release = self.kind != "ready";
        let message = self.message.take();
        let action = match Setup.resume(self) {
            HostAction::Effect(action) | HostAction::Throw(action) => action,
            HostAction::Finish(()) => unreachable!(),
        };
        json!({
            "action":action,"release":release,"errorName":"TimeoutError",
            "message":if matches!(action, Decision::Throw{key:"lost"}) {
                Some("Managed worker setup no longer owns the reserved slot")
            }else{message.as_deref()}
        })
    }
}
pub(crate) fn ready_settlement() -> Value {
    json!({"action":Decision::call("ready",[]),"release":false})
}

pub(crate) fn hook_layers(common: bool) -> Option<[&'static str; 2]> {
    common.then_some(["common", "local"])
}

pub(super) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    Ok(match operation {
        "teamPortWorkerSource" => {
            let facts = decode::<Sources>(input)?;
            let source = facts.select();
            let projection = match (source, input.get("staticOverlay")) {
                ("template", Some(facts)) => Some(decode::<Overlay>(facts)?.admit()),
                _ => None,
            };
            json!({"source":source,"omit":facts.omit(source),"projection":projection,"hooks":hook_layers(facts.common),
                "guards":(!facts.lead_options).then(empty_guards),
                "overlay":if facts.options_factory { Decision::call("factory",[]) } else {
                    Decision::Finish { value: () }}
            })
        }
        "teamPortWorkerOverlay" => decode::<Overlay>(input)?.admit(),
        "teamPortWorkerGuards" => decode::<Guards>(input)?.missing(),
        "teamPortWorkerResult" => decode::<Settlement>(input)?.result(),
        _ => return Err(Fault::new("TypeError", "Invalid worker port operation")),
    })
}
