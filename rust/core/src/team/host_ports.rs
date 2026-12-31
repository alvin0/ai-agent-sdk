//! Live team capabilities never leave their JS realm. Each callback boundary
//! reports a snapshot of its handles and outcome, never individual field reads.
#[cfg(feature = "js-glue")]
pub(crate) enum Attachment {
    Initialize,
    Retain,
    Detach,
    Dispose,
    Ignore,
}
#[cfg(feature = "js-glue")]
impl Attachment {
    pub(crate) fn after<E>(method: &str, pending: impl FnOnce() -> Result<bool, E>) -> Result<Self, E> {
        Ok(match method {
            "init" => Self::Initialize,
            "attach" if pending()? => Self::Retain,
            "detach" => Self::Detach,
            "dispose" => Self::Dispose,
            _ => Self::Ignore,
        })
    }

    pub(crate) fn name<T, E>(supplied: Option<T>, definition: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        supplied.map_or_else(definition, Ok)
    }
}

mod delivery;
mod facade;
mod leases;
mod policy;
pub(crate) use policy::{control_exit, control_receipt};
mod worker;
use crate::io::bridge::policy::Fault;
use serde::Deserialize;
use serde_json::{Value, json};
pub(crate) use worker::{hook_layers, ready_settlement};

pub(crate) fn validate_depth(f: &Value) -> Result<Value, Fault> {
    super::prompt::depth(f)
}

fn decode<'a, T: Deserialize<'a>>(input: &'a Value) -> Result<T, Fault> {
    T::deserialize(input).map_err(|_| Fault::new("TypeError", "Invalid team host receipt"))
}

pub(crate) mod operation;
#[cfg(feature = "js-glue")]
pub(crate) use policy::member_route;
#[derive(Deserialize)]
struct PeerStart<'a> {
    effect: Option<&'a str>,
    capability: Option<&'a str>,
    pending: bool,
    draining: bool,
}

pub(crate) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    match operation {
        name if name.starts_with("teamPortFacade") => facade::dispatch(name, input),
        name if name.starts_with("teamPortWorker") => worker::dispatch(name, input),
        "teamPortStore" => Ok(json!({"open":input==true,"snapshot":{"action":"snapshot"},
            "member":0,"tool":"memoryNote"})),
        "teamPortDelivery" => delivery::options(input),
        "teamPortTask" => Ok(match input.as_str() {
            Some("taskCreate") => json!("create"),
            Some("taskUpdate") => json!("update"),
            Some("taskList") => json!("list"),
            _ => Value::Null,
        }),
        "teamPortQueues" => Ok(leases::queues()),
        "teamPortCollision" => leases::collision(input),
        "teamPortBatch" => leases::check(input),
        name if name.starts_with("teamPortPeer") => peer(name, input),
        _ => Err(Fault::new("TypeError", "Unknown team port operation")),
    }
}

pub(crate) fn failure_class(code: &str) -> &'static str {
    if code == "TEAM_RESULT_TYPE" {
        return "TypeError";
    }
    match policy::control_error([code == "INVALID_ARGUMENTS", code.starts_with("TEAM_")]) {
        "argument" => "ModelArguments",
        "sdk" => "AgentSdkError",
        _ => "Error",
    }
}

fn drain(input: &Value) -> Value {
    let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
    let timeout = input.get("timeoutMs").and_then(Value::as_u64).unwrap_or(30_000);
    let (subject, verb, code) = if input.get("member") == Some(&Value::Bool(true)) {
        ("member", "cancel", "TEAM_CANCELLATION_TIMEOUT")
    } else {
        ("team", "dispose", "TEAM_DISPOSE_TIMEOUT")
    };
    let message = format!("A2A {subject} '{name}' did not {verb} within {timeout}ms");
    json!({"timeout":timeout,"error":{"name":"AgentSdkError","code":code,"message":message}})
}

fn peer(operation: &str, input: &Value) -> Result<Value, Fault> {
    let result = match operation {
        "teamPortPeerLookup" => match decode::<(bool, Option<&str>)>(input)? {
            (true, Some("attached")) => "wake",
            (true, _) => "skip",
            (false, Some(_)) => "invoke",
            (false, None) => return Err(Fault::new("Error", "linked agent is no longer attached")),
        },
        "teamPortPeerStart" => {
            let PeerStart {
                capability,
                effect,
                pending,
                draining,
            } = decode(input)?;
            let route = policy::peer_start([capability.is_some(), pending, draining, capability == Some("linked")]);
            return Ok(match route {
                "inject" | "transport" if capability != effect => {
                    json!({"message":"Invalid hosted delivery capability","track":false})
                }
                "inject" | "transport" => json!({"port":route,"track":route=="transport"}),
                _ => json!(route),
            });
        }
        "teamPortPeerEvent" => {
            let [started, cancelled] = decode::<[bool; 2]>(input)?;
            return Ok(json!(super::coordination::terminal_event(started, cancelled, true)));
        }
        "teamPortPeerWake" => return Ok(json!(decode::<[bool; 2]>(input)? == [false, true])),
        "teamPortPeerIdle" => match decode::<[bool; 2]>(input)? {
            [true, _] => "deliveries",
            [false, true] => "idle",
            _ => "done",
        },
        "teamPortPeerFailure" => {
            if input == "cancelled" {
                "cause"
            } else {
                "error"
            }
        }
        "teamPortPeerInput" => {
            if input == false {
                "skip"
            } else {
                "run"
            }
        }
        "teamPortPeerDrain" => return Ok(drain(input)),
        _ => return Err(Fault::new("TypeError", "Unknown team port operation")),
    };
    Ok(json!(result))
}

#[cfg(test)]
mod tests {
    use super::{Fault, dispatch, json};

    #[test]
    fn session_delivery_limits_and_absent_values() -> Result<(), Fault> {
        for (key, value, error) in [
            ("maxMessages", 9_007_199_254_740_991_u64, None),
            ("maxMembers", 0, Some("maxMembers must be a positive integer")),
            ("observerTimeoutMs", 2_147_483_647, None),
            (
                "operationTimeoutMs",
                2_147_483_648,
                Some("Timeout must be a bounded integer number of milliseconds"),
            ),
        ] {
            let result = dispatch(
                "teamPortDelivery",
                &json!({"object":true,"entries":[[key,"number",value]]}),
            );
            assert_eq!(result.err().map(|fault| fault.message).as_deref(), error);
        }
        let entries = json!([
            ["unknown", "number", 1],
            ["maxMembers", "null", null],
            ["maxMessages", "number", 9]
        ]);
        let result = dispatch("teamPortDelivery", &json!({"object":true,"entries":entries}))?;
        assert_eq!(result.get("delivery"), Some(&json!(["maxMessages"])));
        Ok(())
    }

    #[test]
    fn guard_scope_and_hook_order() -> Result<(), Fault> {
        let guards = dispatch(
            "teamPortWorkerGuards",
            &json!({
                "approvals":false,"sameApprovals":false,"interceptors":1,"sameInterceptors":false,
                "hooks":[
                    [true,[["shared",[["boolean",false]]]]],
                    [false,[["local",[["boolean",true],["null"]]],["background",[["boolean",true]]]]]
                ]
            }),
        )?;
        assert_eq!(
            guards,
            json!({"approvals":false,"interceptors":true,"unsharedHooks":["local"]})
        );
        assert_eq!(super::hook_layers(true), Some(["common", "local"]));
        assert_eq!(super::hook_layers(false), None);
        Ok(())
    }
}
