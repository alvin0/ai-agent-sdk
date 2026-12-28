//! Live team capabilities never leave their JS realm. Each callback boundary
//! reports a snapshot of its handles and outcome, never individual field reads.
mod delivery;
mod facade;
mod leases;
pub(crate) use leases::released;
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Control<'a> {
    member: u32,
    tool: &'a str,
    board: bool,
    store: bool,
    closed: bool,
}

mod operation;
#[cfg(feature = "js-glue")]
pub(crate) use operation::{Route, route};
#[derive(Deserialize)]
struct PeerStart<'a> {
    effect: Option<&'a str>,
    capability: Option<&'a str>,
    pending: bool,
    draining: bool,
}

pub(crate) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    let result = match operation {
        name if name.starts_with("teamPortFacade") => return facade::dispatch(name, input),
        name if name.starts_with("teamPortWorker") => return worker::dispatch(name, input),
        "teamPortStore" => {
            return Ok(json!({"open":input==true,"snapshot":{"action":"snapshot"},
            "member":0,"tool":"memoryNote"}));
        }
        "teamPortDelivery" => return delivery::options(input),
        "teamPortTask" => {
            return Ok(match input.as_str() {
                Some("taskCreate") => json!("create"),
                Some("taskUpdate") => json!("update"),
                Some("taskList") => json!("list"),
                _ => Value::Null,
            });
        }
        "teamPortLaunch" => return Ok(json!(input != true)),
        "teamPortCancel" => {
            let started: Vec<bool> = decode(input)?;
            return Ok(json!(
                started
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, s)| (!s).then_some(i))
                    .collect::<Vec<_>>()
            ));
        }
        "teamPortQueues" => return Ok(leases::queues()),
        "teamPortLease" => return leases::admit(input),
        "teamPortCollision" => return leases::collision(input),
        "teamPortBatch" => return leases::check(input),
        "teamPortControl" | "teamPortMember" | "teamPortQuiet" => {
            return operation::dispatch(operation, input);
        }
        "teamPortAbort" => policy::control_entry([true, input == "spawnBatch"]),
        "teamPortSteer" => "Team lead received steering",
        "teamPortControlWait" => {
            let (deadline, available): (bool, Vec<bool>) = decode(input)?;
            let indices: Vec<_> = available
                .iter()
                .enumerate()
                .filter_map(|(i, &live)| live.then_some(i))
                .collect();
            return Ok(json!({"indices":indices, "mode":"any",
                "clock":policy::control_wait([deadline,!indices.is_empty()])}));
        }
        "teamPortDeadline" => policy::deadline_result(decode(input)?),
        "teamPortInterrupt" => policy::wait_outcome(decode(input)?),
        "teamPortSpawn" => {
            let disposition = policy::spawn([true, input["code"] == "TEAM_SPAWN_ABORTED", input["argument"] == true]);
            return Ok(json!({"abort":disposition=="abort","message":input["message"],
                "kind":if disposition=="invalid" {"TypeError"}else{"Error"}}));
        }
        name if name.starts_with("teamPortPeer") => return peer(name, input),
        _ => return Err(Fault::new("TypeError", "Unknown team port operation")),
    };
    Ok(json!(result))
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
            return Ok(match decode::<[bool; 2]>(input)? {
                [_, true] => json!("member-run-cancelled"),
                [true, false] => json!("member-run-error"),
                [false, false] => Value::Null,
            });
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

    #[test]
    fn cancelled_generations_release_only_unstarted_promises() -> Result<(), Fault> {
        assert_eq!(
            dispatch("teamPortCancel", &json!([false, true, true, false]))?,
            json!([0, 3])
        );
        assert!(
            dispatch(
                "teamPortLease",
                &json!({"operation":"register","previous":2,"generation":1})
            )
            .is_err()
        );
        assert_eq!(
            dispatch(
                "teamPortLease",
                &json!({"operation":"ready","attached":true,
            "started":false,"aborted":true})
            )?,
            json!(false)
        );
        Ok(())
    }
}
