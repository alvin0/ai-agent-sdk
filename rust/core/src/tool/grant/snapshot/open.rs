//! Direct turn admission. No host work is issued until both the bounds and
//! program graph are admitted. The consumer invokes the action on first pull.
use super::{Input, Node, Purpose};
use crate::io::bridge::policy::Fault;
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction};
use serde_json::{Map, Value, json};

pub(super) struct Open<'a>(pub &'a Input, pub &'a Node);
impl HostOperation for Open<'_> {
    type Effect = WireAction<&'static str, (Value,)>;
    type Output = ();
    type Error = Fault;
    type Receipt = Option<Value>;

    fn resume(&mut self, receipt: Option<Value>) -> HostAction<Self::Effect, (), Fault> {
        let Some(mut plan) = receipt else {
            return HostAction::Finish(());
        };
        let Self(input, root) = *self;
        let agent = matches!(input.purpose, Purpose::Agent);
        let Some(plan) = plan.as_object_mut() else {
            return HostAction::Throw(Fault::new("TypeError", "Invalid program grant packet"));
        };
        let inline = agent && plan.get("ask").and_then(Value::as_bool) == Some(true);
        plan.insert("ask".into(), json!(inline));
        compose(root, plan, agent, inline);
        let wait = plan.get("askTimeoutMs").cloned();
        let Some(execution) = plan.get_mut("execution") else {
            return HostAction::Throw(Fault::new("TypeError", "Invalid turn execution"));
        };
        let deadlines = execution.get("deadlines").cloned().unwrap_or_default();
        let Some(config) = execution.get_mut("config").and_then(Value::as_object_mut) else {
            return HostAction::Throw(Fault::new("TypeError", "Invalid turn config"));
        };
        bounds(input, root, config);
        if inline {
            let mut user_input = Map::new();
            if let Some(timeout) = wait.filter(|v| !v.is_null()) {
                user_input.insert("timeoutMs".into(), timeout);
            }
            config.insert("userInput".into(), Value::Object(user_input));
        }
        config.insert("approvalBroker".into(), json!(root.get("approvals").is_some()));
        // Only `false` and a function change how the model reads a tool error.
        let rendering = root.get("toolErrorRendering");
        let custom = rendering.is_some_and(|v| v.get("callable").and_then(Value::as_bool) == Some(true));
        let plain = rendering.and_then(Value::as_bool) == Some(false);
        config.insert("legacyToolErrors".into(), json!(custom || plain));
        config.insert("customToolErrors".into(), json!(custom));
        let mut limits = Map::new();
        for key in ["maxModelResponseBytes", "maxModelStreamEvents"] {
            if let Some(value) = root.get(key).filter(|v| !v.is_null()) {
                limits.insert(key.into(), value.clone());
            }
        }
        limits.insert("deadlines".into(), deadlines);
        config.insert("modelLimits".into(), Value::Object(limits));
        HostAction::Effect(WireAction::call("open", (Value::Object(std::mem::take(plan)),)))
    }
}

fn compose(root: &Node, plan: &mut Map<String, Value>, agent: bool, inline: bool) {
    let prompt = root.get("system").and_then(Value::as_str);
    let system = if agent {
        let mode = crate::mode::instructions(plan.get("mode").and_then(Value::as_str).unwrap_or_default(), inline);
        if prompt.is_some_and(|s| !s.is_empty()) {
            plan.insert("instructions".into(), json!("agent-system"));
        }
        Some(
            [prompt.unwrap_or_default(), &mode]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n"),
        )
    } else {
        // An empty prompt leaves the request without system text.
        prompt.filter(|text| !text.is_empty()).map(str::to_owned)
    };
    let system = if plan
        .get("execution")
        .and_then(|v| v.get("commentary"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        Some(crate::agent_loop::content::system(
            &json!({"system":system,"commentary":root.get("commentary")}),
        ))
    } else {
        system.map(Value::String)
    };
    if plan.get("forced").and_then(Value::as_bool) == Some(true) {
        plan.insert(
            "forcedSystem".into(),
            crate::agent_loop::content::system(&json!({"system":system,"forced":true})),
        );
    }
    if let Some(value) = system {
        plan.insert("system".into(), value);
    }
}
fn bounds(input: &Input, root: &Node, config: &mut Map<String, Value>) {
    let bounds = input.resolve(root.get("bounds"));
    if let Some(b) = bounds {
        let mut guards = Map::new();
        for (key, name) in [
            ("consecutiveToolErrorWarningAt", "errorWarning"),
            ("repeatToolWarningAt", "repeatWarning"),
            ("toolCycleWarningAt", "cycleWarning"),
            ("maxToolCycleLength", "maximumCycleLength"),
            ("maxConsecutiveToolErrors", "errors"),
            ("repeatToolLimit", "repeats"),
            ("toolCycleLimit", "cycles"),
        ] {
            if let Some(value) = b.get(key).filter(|v| *v != "auto") {
                guards.insert(name.into(), value.clone());
            }
        }
        config.insert("guardLimits".into(), Value::Object(guards));
        // The snapshot encodes an array as a node reference, not the thresholds themselves.
        if let Some(thresholds) = input.resolve(b.get("toolBudgetRemindAt")) {
            config.insert(
                "toolBudgetRemindAt".into(),
                Value::Array(thresholds.items().flatten().cloned().collect()),
            );
        }
        for (key, name) in [
            ("maxToolResultTokens", "maxToolResultTokens"),
            ("finalReportReserveTokens", "finalReportReserveTokens"),
            ("onExhausted", "toolBudgetPolicy"),
        ] {
            if let Some(value) = b.get(key) {
                config.insert(name.into(), value.clone());
            }
        }
    }
}
