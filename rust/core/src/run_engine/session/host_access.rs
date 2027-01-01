//! Immutable session bindings. The host retains functions, symbols, object
//! identities and promises. No field of a declaration is read through a callback.
use super::JsonSession;
use crate::run_engine::wire::{WireFault, decode, encode};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) mod config;
mod pull;
#[derive(Deserialize)]
pub(super) struct Opening {
    #[serde(default)]
    dynamic: bool,
    profile: Profile,
    attachment: Attachment,
    team: Option<Team>,
}
impl Opening {
    pub(super) fn attaches_team(&self) -> bool {
        self.team.is_some()
    }

    pub(super) fn resolve(&self) -> config::Open<'_> {
        self.for_catalog(self.dynamic)
    }

    pub(super) fn for_catalog(&self, dynamic: bool) -> config::Open<'_> {
        config::Open {
            project_team: dynamic.then_some(true),
            profile: self.profile.resolve_for(self.team.is_some()),
            attachment: self.attachment.resolve(),
            team: self.team.as_ref().map(Team::resolve),
            managed: self.team.as_ref().map(|_| self.profile.managed()),
        }
    }
}
mod lease;
pub(super) mod leases;
use config::{Attachment, Profile};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Request {
    Profile(Box<Profile>),
    Configure(Box<super::agent::SessionOptions>),
    Compaction(super::agent::options::Compaction),
    Operation(crate::team::host_ports::operation::Operation),
    Worker(crate::team::drive::worker::Worker),
    Drive(crate::team::drive::Request),
    Pull(pull::Pull),
    Stop(pull::Stop),
    Open(Box<Opening>),
    HistoryFailure { serialized: bool },

    Observer([bool; 2]),
    Release(Release),
    Snapshot(Snapshot),
    Availability(Availability),

    Denial { closed: bool },
    Errors,
}

#[derive(Deserialize)]
struct System {
    team: bool,
    supplied: bool,
    managed: bool,
    skills: bool,
    forced: bool,
}
#[derive(serde::Serialize)]
struct Source {
    placeholder: &'static str,
    source: &'static str,
    external: bool,
    forced: bool,
}

impl System {
    fn resolve(self) -> Source {
        let System {
            team,
            supplied,
            managed,
            skills,
            forced,
        } = self;
        let source = match (skills, managed) {
            (false, _) => "definition",
            (_, true) => "managed",
            _ => "owner",
        };
        let external = team && !supplied;
        Source {
            placeholder: "",
            external,
            source,
            forced: forced && !external,
        }
    }
}

#[derive(Deserialize)]
struct Team {
    owner: bool,
    running: bool,
    supported: bool,
}
impl Team {
    fn resolve(&self) -> Value {
        let Team {
            owner,
            running,
            supported,
        } = self;
        json!({
            "admit": !owner && !running && *supported,
            "role":"lead", "tools":"full",
        })
    }
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(default)]
    activated: usize,
}
impl Snapshot {
    fn resolve(self) -> Value {
        json!({"version": 1, "skills": self.activated != 0})
    }
}

impl Request {
    fn packet(self) -> Result<String, WireFault> {
        let reply = match self {
            Self::Operation(input) => return encode(&input.resolve()),
            Self::Worker(input) => return encode(&input.resolve()),
            Self::Drive(input) => return encode(&input.resolve()),
            Self::Pull(input) => input.plan(),
            Self::Stop(input) => input.plan(),
            Self::Compaction(policy) => json!(policy.source()),
            Self::Configure(options) => return encode(&options.configuration()),
            Self::Profile(p) => return encode(&p.resolve()),
            Self::Open(open) => return encode(&open.resolve()),
            Self::HistoryFailure { serialized } => {
                if serialized {
                    Value::Null
                } else {
                    json!({"kind":"TypeError","message":"history value must be JSON-serializable"})
                }
            }

            Self::Observer(facts) => json!(leases::observer(facts)),
            Self::Release(input) => input.resolve(),

            Self::Availability(input) => input.resolve(),
            Self::Snapshot(input) => input.resolve(),
            Self::Denial { closed } => {
                use crate::agent_definition::session_options;
                let error = session_options::require_open(closed)
                    .err()
                    .unwrap_or_else(session_options::unavailable);
                json!({"kind":error.name,"message":error.message})
            }
            Self::Errors => errors(),
        };
        encode(&reply)
    }
}

#[derive(Deserialize)]
pub(super) struct Release {
    kind: String,
    sealed: bool,
    closing: bool,
    active: bool,
    #[serde(default)]
    observer: bool,
}
impl Release {
    pub(super) fn resolve(&self) -> Value {
        release_receipt([
            self.kind == "cancel",
            self.kind == "reset",
            self.sealed,
            self.closing,
            self.active || (self.observer && self.kind != "cancel"),
        ])
    }
}

#[derive(Deserialize)]
struct Availability {
    pending: bool,

    signal: bool,
    aborted: bool,
}
impl Availability {
    fn resolve(self) -> Value {
        lease::resolve(lease::Status::Idle([self.pending, self.signal, self.aborted]))
    }
}

fn errors() -> Value {
    let error = |message: &str| json!({"kind":"Error","message":message});
    json!({
        "ownership": {"kind":"AgentSdkError","code":"TEAM_AGENT_OWNERSHIP_INVALID",
            "message":"Runtime team members must be agents from the same runtime"},
        "catalog": error("Expected a captured tool catalog"),
        "toolSlot": error("Unknown configured tool capability"),
        "lead": error("Missing managed lead capabilities"),
        "team": error("The session cannot use a team-owned run engine"),
        "managed": error("Missing managed team session"),
        "compact": error("cannot compact an agent session while a run is active"),
        "reset": error("cannot reset an agent session while a run is active"),
        "close": error("cannot close an agent session while a run is active"),
        "continuation": error("Missing detached tool continuation binding"),
        "logger": error("runtime tool source logger is unavailable"),
    })
}

impl JsonSession {
    pub fn host_access(packet: &str) -> Result<String, WireFault> {
        decode::<Request>(packet)?.packet()
    }
}

fn release_receipt(facts: [bool; 5]) -> Value {
    lease::resolve(lease::Status::Release(facts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_settings_keep_catalog_and_system_rules() -> Result<(), WireFault> {
        let resolved = JsonSession::host_access(
            r#"{"profile":{"mode":"basic","broker":true,"skills":0,"managed":false,"team":false,
            "code":true,"sessionCode":false,"additional":true,"array":true,
            "turns":3,"calls":"auto","overridePolicy":false,"disabled":false,
            "observation":false,"noop":false,"retained":false,
            "native":0,"agent":"example","instructions":0}}"#,
        );
        let decoded = resolved.and_then(|text| decode::<Value>(&text));
        let profile = decoded?;
        assert_eq!(profile.get("catalog").and_then(Value::as_str), Some("effective"));
        assert_eq!(profile.get("refresh").and_then(Value::as_str), Some("forced"));
        assert_eq!(profile.get("broker").and_then(Value::as_bool), Some(false));
        assert_eq!(profile.get("observerTimeout").and_then(Value::as_f64), Some(30_000.0));
        Ok(())
    }

    #[test]
    fn attached_system_and_overlay_are_independent() {
        let supplied = System {
            team: true,
            supplied: true,
            managed: true,
            skills: true,
            forced: true,
        };
        assert_eq!(
            json!(supplied.resolve()),
            json!({"placeholder":"","source":"managed","external":false,"forced":true})
        );
        let deferred = System {
            team: true,
            supplied: false,
            managed: false,
            skills: true,
            forced: true,
        };
        assert_eq!(
            json!(deferred.resolve()),
            json!({"placeholder":"","source":"owner","external":true,"forced":false})
        );
    }
}
