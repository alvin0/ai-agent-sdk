//! Admission on immutable entry data. Live references stay with the host.
use super::{
    JsonSession,
    host_access::{Opening, config::Open, leases},
};
use crate::{
    agent_definition::session_options::{admit_limits, known_limit},
    entry_snapshot::{Node, Snapshot},
    io::bridge::policy::Fault,
    js_json_utf16,
    tool::grant::snapshot::turn::{HOOKS, LIFECYCLE, valid_guards},
};
use serde_json::{Value, json};

use serde::{Deserialize, Serialize};

mod launch;
mod managed_open;
use crate::run_engine::host_executor::{HostAction, HostOperation};

type Input = Snapshot<Purpose>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Purpose {
    ManagedTeam,
    ManagedOpen(Value),
    Options,
    Worker(Box<super::host_access::config::Profile>),
    Support,
    Guards,
    Member(Invocation),
    Invocation(Invocation),
}

// No Value map for the fixed part of admission. The optional graph still
// preserves user keys and JS identity for the open-ended invocation options.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Invocation {
    open: Option<Box<Opening>>,
    mode: String,
    active: bool,
    compact: bool,
    observer: bool,
    stream: bool,
    runtime: bool,
    lifecycle: bool,
    overlay: bool,
    external: bool,
    storage: bool,
    bound: bool,
    tracker: bool,
    tracking: bool,
    one_shot: bool,
    pending: bool,
    skills: bool,
    existing: bool,
    inject: bool,
    closed: bool,
    foreign: bool,
    sealed: bool,
    running: bool,
    history: bool,
    memory_instance: bool,
    memory_identity: bool,
    trace: bool,
    team: bool,
    programs: bool,
    broker: bool,
    input: bool,
    format: Option<String>,
    supported: bool,
    dynamic: bool,
    placeholder: bool,
    standard: bool,
    deep: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RunBinding {
    #[serde(skip_serializing_if = "Option::is_none")]
    launch: Option<launch::Launch>,
    managed: bool,
    probe_history: bool,
    publish: bool,
    identity: &'static str,
    refresh: bool,
    format: &'static str,
    model: bool,
    memory: &'static str,
    tracker: &'static str,
    success: Settlement,
    discovery: bool,
}
#[derive(Serialize)]
struct Settlement {
    lease: &'static str,
    aborted: &'static str,
    caller: bool,
    pending: &'static str,
    published: &'static str,
}
#[derive(Serialize)]
struct Strict {
    image: bool,
    document: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Grant<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    open: Option<Open<'a>>,
    reusable: Option<Value>,
    run: RunBinding,
    history: bool,
    memory: bool,
    independent: bool,
    track: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    strict_input: Option<Strict>,
}

fn supports(input: &Input, root: &Node) -> bool {
    let field = |key| input.resolve(root.get(key));
    let lifecycle = |source: &Node| {
        source
            .own_keys()
            .all(|key| LIFECYCLE.contains(&key) && input.resolve(source.get(key)).is_some_and(|v| v.length().is_some()))
    };
    if let Some(u) = field("usagePolicy") {
        if u.get("onMissing").and_then(Value::as_str) == Some("estimate") {
            let Some(estimator) = input.resolve(u.get("estimator")) else {
                return false;
            };
            if !estimator.get("estimate").is_some_and(Value::is_object)
                || !estimator
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.trim().is_empty())
            {
                return false;
            }
        }
        if u.get("estimateTimeoutMs")
            .is_some_and(|v| !v.as_u64().is_some_and(|t| (1..=2_147_483_647).contains(&t)))
        {
            return false;
        }
    }
    if let Some(trace) = field("trace") {
        for (key, size) in [("traceId", 32), ("parentSpanId", 16)] {
            let valid =
                |s: &str| s.len() == size && s.bytes().all(|b| b.is_ascii_hexdigit()) && s.bytes().any(|b| b != b'0');
            if trace.get(key).is_some_and(|v| !v.as_str().is_some_and(valid)) {
                return false;
            }
        }
    }
    field("runtimeLimits").is_none_or(|n| n.own_keys().all(known_limit) && valid_guards(n))
        && field("hooks").is_none_or(|n| n.own_keys().all(|k| HOOKS.contains(&k)))
        && field("lifecycleHooks").is_none_or(|n| {
            if n.length().is_some() {
                n.items().all(|v| input.resolve(v).is_some_and(lifecycle))
            } else {
                lifecycle(n)
            }
        })
        && root.get("ledgerLimits").is_none()
        && (root.get("imageRetention").is_none() || root.get("history").is_none() && root.get("team").is_none())
}

// Fold the changing facts into the existing admission. The session profile
// already owns the catalog, trace, system and stream defaults.
fn invocation(f: &Invocation, root: &Node, launch: Option<launch::Launch>) -> RunBinding {
    let delivery = f.stream || matches!(launch, Some(launch::Launch::CallUser { key: "observe", .. }));
    RunBinding {
        launch,
        managed: f.team,
        probe_history: !f.team,
        publish: delivery,
        identity: if delivery {
            "delivery"
        } else if f.trace {
            "session"
        } else {
            "fresh"
        },
        refresh: f.overlay || f.external,
        format: if root.get("outputFormat").is_some_and(|v| !v.is_null()) {
            "invocation"
        } else {
            "definition"
        },
        model: root.get("model").is_some(),
        memory: leases::storage_lease([f.storage, f.bound]),
        tracker: leases::observer([f.tracker, f.tracking]),
        success: Settlement {
            caller: f.runtime && f.lifecycle,
            pending: leases::cleanup_failure([false]),
            published: leases::cleanup_failure([true]),
            aborted: "report",
            lease: leases::lifecycle([f.runtime && f.lifecycle, f.one_shot, f.lifecycle]),
        },
        discovery: f.pending || f.skills,
    }
}

fn admission(supported: bool, f: &Invocation, root: &Node) -> Result<String, Fault> {
    let launch = match launch::Entry(f).resume(root.get("onEvent").is_some()) {
        HostAction::Throw(()) => {
            let fault = if f.compact { "compact" } else { "busy" };
            return Ok(json!({"busy":fault}).to_string());
        }
        HostAction::Finish(()) => None,
        HostAction::Effect(action) => Some(action),
    };
    let mut run = invocation(f, root, launch);
    if !supported || f.closed || f.foreign || f.sealed || !f.existing && f.running {
        return Ok(Value::Null.to_string());
    }
    let strict = |key| root.get(key).is_some_and(|v| v == "strict");
    let image = strict("imagePolicy");
    let document = strict("documentPolicy");
    let open = f.open.as_ref().map(|o| o.resolve());
    if let Some(open) = &open {
        run.discovery |= open.profile.skills;
    }
    // A successful open with no one-time attachments can issue the
    // same idle lease as a subsequent empty method call. The host binds
    // it only after construction succeeds, to the new session identity.
    let shared_memory = !f.existing && f.memory_instance && f.memory_identity;
    let reusable = (f.existing || f.open.is_some() && !f.history && !shared_memory && !f.external)
        && !f.runtime
        && !f.compact
        && !f.inject
        && !f.overlay
        && !f.pending
        && !f.team
        && !f.dynamic
        && root.own_keys().next().is_none();
    serde_json::to_string(&Grant {
        open,
        // Match a live host lease against this exact shape. Option and
        // session identities are capabilities and never enter JSON.
        reusable: reusable.then(|| {
            json!({"keys":0,"closed":false,"foreign":false,"sealed":false,
            "active":false,"observer":false,"runtime":false,"overlay":false,"dynamic":false})
        }),
        run,
        history: !f.existing && f.history,
        memory: shared_memory,
        independent: f.team || f.programs,
        track: f.runtime && f.lifecycle,
        strict_input: (image || document).then_some(Strict { image, document }),
    })
    .map_err(|_| Fault::new("TypeError", "Invalid session entry"))
}

impl Invocation {
    fn permits(&self, structured: bool) -> bool {
        let mode = self.mode.as_str();
        let basic = mode == "basic";
        let ask = self.broker && !basic && self.input;
        !self.dynamic
            && (!self.placeholder || self.standard)
            && (basic || !self.broker || ask)
            && JsonSession::admits_mode(
                [mode == "deep", mode == "deep-human-in-loop", basic],
                [ask, self.deep, structured],
            )
    }
}

fn admit(input: &Input) -> Result<String, Fault> {
    let root = input
        .root()
        .ok_or_else(|| Fault::new("TypeError", "Invalid session entry"))?;
    if let Purpose::ManagedOpen(open) = &input.purpose {
        return managed_open::open(open).map(|receipt| receipt.to_string());
    }
    if let Purpose::Member(facts) = &input.purpose {
        // Team preflight has no invocation graph and creates no lease.
        return Ok(
            (supports(input, root) && facts.permits(facts.format.as_deref() == Some("json_schema"))).to_string(),
        );
    }
    if let Purpose::Invocation(facts) = &input.purpose {
        let format = root.get("outputFormat").filter(|v| !v.is_null());
        let structured = if format.is_some() {
            input
                .resolve(format)
                .and_then(|n| n.get("type"))
                .and_then(Value::as_str)
                == Some("json_schema")
        } else {
            facts.format.as_deref() == Some("json_schema")
        };
        let supported = facts.supported
            && facts.permits(structured)
            && root.own_keys().all(|k| {
                matches!(
                    k,
                    "signal"
                        | "model"
                        | "maxTokens"
                        | "onEvent"
                        | "outputFormat"
                        | "imagePolicy"
                        | "documentPolicy"
                        | "validateOutput"
                )
            });
        return admission(supported, facts, root);
    }
    if matches!(input.purpose, Purpose::ManagedTeam) {
        return super::team_sessions::admit_team(input, root).map(|receipt| receipt.to_string());
    }
    if matches!(input.purpose, Purpose::Guards) {
        return Ok(valid_guards(root).to_string());
    }
    if matches!(input.purpose, Purpose::Options | Purpose::Worker(_)) {
        if root.get("history").is_some()
            && let Some(n) = input.resolve(root.get("historyLimits"))
        {
            crate::history::storage::limits(&mut |k, _| Ok(n.get(k).cloned().unwrap_or_default()))?;
        }
        if let Some(limits) = input.resolve(root.get("runtimeLimits")) {
            admit_limits(limits)?;
        }
    }
    option_receipt(input, root)
}

fn option_receipt(input: &Input, root: &Node) -> Result<String, Fault> {
    let mut result = json!({"supported":supports(input,root),
        "emptyLimits":root.get("runtimeLimits").is_none_or(Value::is_null).then(||json!({})),
        "normalize":root.get("imageRetention").is_some() || root.get("toolErrorRendering").is_some(),
        "image":root.get("imageRetention").is_some(),"rendering":root.get("toolErrorRendering").is_some()});
    if let Purpose::Worker(profile) = &input.purpose {
        let profile =
            serde_json::to_value(profile.resolve()).map_err(|_| Fault::new("TypeError", "Invalid session entry"))?;
        if let Some(fields) = result.as_object_mut() {
            fields.insert("profile".into(), profile);
        }
    }
    Ok(result.to_string())
}
impl JsonSession {
    pub fn admit_entry(packet: &str) -> String {
        let result = serde_json::from_str::<Input>(&js_json_utf16::encode(packet))
            .map_err(|_| Fault::new("TypeError", "Invalid session entry"))
            .and_then(|input| admit(&input));
        js_json_utf16::decode(result.unwrap_or_else(|error| json!({"error":error}).to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn managed(nodes: Value) -> serde_json::Result<Value> {
        let packet = json!({"purpose":"managedTeam", "nodes":nodes});
        serde_json::from_str(&JsonSession::admit_entry(&packet.to_string()))
    }

    #[test]
    fn factories_and_explicit_restrictions_disable_implicit_lead_tools() -> serde_json::Result<()> {
        let factory = managed(json!([[null,null,{"workerFactory":{"callable":true},"workerTemplate":[2]}]]))?;
        assert_eq!(factory.get("create"), Some(&Value::Bool(false)));
        assert_eq!(factory.get("workerUsesLeadTools"), Some(&Value::Bool(false)));
        let stripped = managed(json!([[null,null,{"inheritLeadTools":false}]]))?;
        assert_eq!(stripped.get("stripInherited"), Some(&Value::Bool(true)));
        assert_eq!(stripped.get("workerUsesLeadTools"), Some(&Value::Bool(false)));
        Ok(())
    }

    #[test]
    fn context_errors_precede_duplicate_names() -> serde_json::Result<()> {
        let result = managed(json!([
            [null,null,{"roles":[1]}], [2,null,{"0":[2],"1":[3]}],
            [null,null,{"name":"author"}], [null,null,{"name":"author","context":"invalid"}]
        ]))?;
        assert_eq!(
            result.pointer("/error/message").and_then(Value::as_str),
            Some("worker context must be 'fresh' or 'fork'")
        );
        Ok(())
    }
}
