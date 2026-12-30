use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{
    exec, fence, grants, outcome,
    path::{self, Collator},
    policy, resources, shell,
};

fn text(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .ok_or_else(|| "Expected a sandbox string argument".into())
}

fn strings(value: &Value) -> Result<Vec<&str>, String> {
    value
        .as_array()
        .ok_or_else(|| "Expected a sandbox array argument".to_owned())?
        .iter()
        .map(text)
        .collect()
}

fn decode<T: DeserializeOwned>(value: &Value) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|error| error.to_string())
}

pub fn call(operation: &str, args: &[Value], compare: &mut Collator<'_>) -> Result<Value, String> {
    if operation.starts_with("node.") {
        return super::node::call(operation, args);
    }
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    let value = match operation {
        "modes" => json!(policy::MODES),
        "networkModes" => json!(policy::NETWORK),
        "protectedSubpaths" => json!(grants::PROTECTED),
        "baseline" => json!(grants::BASELINE),
        "defaultExecOutcomes" => exec::default_outcomes(),
        "breachOrder" => json!(resources::BREACH_ORDER),
        "modeAuthority" => json!(arg(0).as_str().map_or(-1, policy::mode_rank)),
        "networkAuthority" => json!(policy::rank(policy::NETWORK, arg(0))),
        "isSandboxMode" => json!(arg(0).as_str().map_or(-1, policy::mode_rank) >= 0),
        "isNetworkMode" => json!(policy::rank(policy::NETWORK, arg(0)) >= 0),
        "isConfinedMode" => json!(policy::confined(arg(0))),
        "narrowNetwork" => policy::narrow_network(arg(0), args.get(1))?,
        "narrowNetworkRequested" => json!(policy::requested_network(arg(0), args.get(1))?),
        "sandboxScalars" => policy::scalar_shapes(),
        "sandboxChoices" => policy::choices(arg(0), arg(1), compare)?,
        "resolveSandboxPolicy" | "resolveRestrictionGroups" => policy::resolve(arg(0), arg(1), args.get(2), compare)?,
        "confiningPolicy" => {
            if policy::confined(arg(0).get("mode").unwrap_or(&Value::Null)) {
                arg(0).clone()
            } else {
                Value::Null
            }
        }
        "narrowPolicyMode" | "narrowPolicy" => {
            let mode = arg(0).get("mode").unwrap_or(&Value::Null);
            let narrows = policy::rank(policy::MODES, arg(1)) < policy::rank(policy::MODES, mode);
            if operation == "narrowPolicyMode" {
                json!(narrows)
            } else {
                let mut policy = arg(0).clone();
                if narrows && let Some(fields) = policy.as_object_mut() {
                    fields.insert("mode".into(), arg(1).clone());
                }
                policy
            }
        }
        "approval" => {
            let token = (arg(0) == true).then(|| policy::Approval {
                expires: number(arg(1)),
                spent: arg(3) == true,
                scope: arg(4).as_str(),
            });
            json!(policy::approval(token, number(arg(2)))?)
        }
        _ => return call_paths(operation, args, compare),
    };
    Ok(value)
}

fn call_paths(operation: &str, args: &[Value], compare: &mut Collator<'_>) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    let str_arg = |index| text(arg(index));
    let list = |index| strings(arg(index));
    let value = match operation {
        "detectFlavor" => json!(if path::win32(str_arg(0)?) { "win32" } else { "posix" }),
        "isAbsolutePath" => json!(path::absolute(str_arg(0)?)),
        "normalizePath" => json!(path::normalize(str_arg(0)?)),
        "pathSegments" => json!(path::segments(str_arg(0)?)),
        "pathDepth" => json!(path::depth(str_arg(0)?)),
        "parentPath" => json!(path::parent(str_arg(0)?)),
        "ancestorPaths" => json!(path::ancestors(str_arg(0)?)),
        "containsPath" => json!(path::contains(str_arg(0)?, str_arg(1)?)),
        "samePath" => json!(path::comparable(str_arg(0)?) == path::comparable(str_arg(1)?)),
        "joinPath" => json!(path::join(
            str_arg(0)?,
            &strings(&Value::Array(args.get(1..).unwrap_or_default().to_vec()))?
        )),
        "dedupeRoots" => json!(path::dedupe(list(0)?.into_iter().map(str::to_owned), compare)),
        _ => return call_entries(operation, args, compare),
    };
    Ok(value)
}

fn call_entries(operation: &str, args: &[Value], compare: &mut Collator<'_>) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    let str_arg = |index| text(arg(index));
    let value = match operation {
        "orderEntries" => json!(grants::order(decode(arg(0))?, compare)),
        "entriesWithin" => {
            let root = str_arg(0)?;
            let entries: Vec<_> = grants::order(decode(arg(1))?, compare)
                .into_iter()
                .filter(|entry| path::contains(root, &entry.path) && !path::contains(&entry.path, root))
                .collect();
            json!(entries)
        }
        "accessFor" => grants::access(str_arg(0)?, grants::order(decode(arg(1))?, compare).iter(), arg(2)).clone(),
        "accessInLayers" => {
            let entries: Vec<grants::Entry> = decode(arg(1))?;
            grants::access(
                str_arg(0)?,
                entries.iter(),
                args.get(2).unwrap_or(&json!(grants::BASELINE)),
            )
            .clone()
        }
        "grantLayers" | "writableRoots" | "unreadablePaths" | "layerWritableRoots" => {
            let layers = if operation == "layerWritableRoots" {
                decode(arg(0))?
            } else {
                grants::plan(
                    decode(arg(0))?,
                    args.get(1).map_or_else(|| Ok(grants::Options::default()), decode)?,
                    compare,
                )
            };
            match operation {
                "grantLayers" => json!(layers),
                "unreadablePaths" => json!(grants::paths_where(&layers, |access| access == "deny")),
                "layerWritableRoots" => json!(grants::writable(&layers)),
                _ => {
                    let denied = grants::paths_where(&layers, |access| access != "write");
                    json!({ "roots": grants::writable(&layers), "denied": denied })
                }
            }
        }
        _ => return call_commands(operation, args),
    };
    Ok(value)
}

fn call_commands(operation: &str, args: &[Value]) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    let str_arg = |index| text(arg(index));
    let list = |index| strings(arg(index));
    let value = match operation {
        "splitCommands" => {
            let (commands, dynamic) = shell::split_commands(&list(0)?);
            json!({ "commands": commands, "dynamic": dynamic })
        }
        "tokenizeScript" => json!(shell::tokenize(str_arg(0)?)),
        "classifyExec" => exec::classify(&list(0)?),
        "classifyOutcome" => json!(outcome::classify(&decode(arg(0))?, &decode(arg(1))?)),
        "annotateStderr" => json!(outcome::annotate(str_arg(0)?, &decode(arg(1))?, str_arg(2)?)),
        "sandboxViolation" => json!(outcome::violation(&decode(arg(0))?, str_arg(1)?, str_arg(2)?)),
        _ => return call_fence(operation, args),
    };
    Ok(value)
}

fn call_fence(operation: &str, args: &[Value]) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    let str_arg = |index| text(arg(index));
    let list = |index| strings(arg(index));
    let value = match operation {
        "canonicalStart" => json!(fence::start(str_arg(0)?)),
        "canonicalAdvance" => json!(fence::advance(decode(arg(0))?, arg(1))?),
        "fenceAccess" => {
            let baseline = json!(grants::BASELINE);
            json!(fence::access(
                str_arg(0)?,
                &decode::<Vec<grants::Layer>>(arg(1))?,
                if arg(2).is_null() { &baseline } else { arg(2) },
                (str_arg(3)?, arg(4) == true),
            ))
        }
        "fenceAliased" => json!(arg(0).as_f64().is_some_and(fence::aliased)),
        "hasResourceLimits" | "breachedLimit" => resource_case(operation == "hasResourceLimits", arg(0), arg(1))?,
        "unavailableMessage" => {
            let platform = str_arg(0)?;
            let attempted = list(1)?;
            let options = if attempted.is_empty() {
                "no runner is available".into()
            } else {
                format!("tried {}", attempted.join(", "))
            };
            let suffix = args
                .get(2)
                .and_then(Value::as_str)
                .map_or_else(String::new, |detail| format!(" ({detail})"));
            json!(format!(
                "No sandbox backend can confine this execution on {platform}: {options}{suffix}"
            ))
        }
        "deniedMessage" => {
            let path = str_arg(0)?;
            let mode = str_arg(1)?;
            let roots = list(2)?;
            let permitted = if roots.is_empty() {
                "nothing is writable".into()
            } else {
                format!("writable roots: {}", roots.join(", "))
            };
            json!(format!("Sandbox mode '{mode}' denies writing {path} ({permitted})"))
        }
        _ => return Err(format!("Unknown sandbox operation '{operation}'")),
    };
    Ok(value)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

pub(super) fn resource_case(any: bool, first: &Value, second: &Value) -> Result<Value, String> {
    let (usage, limits) = if any { (&Value::Null, first) } else { (first, second) };
    let limit_names = ["wallClockMs", "processes", "memoryBytes", "cpuMs"];
    let usage_names = ["wallClockMs", "peakProcesses", "peakMemoryBytes", "cpuMs"];
    let result = resources::decide(any, |selector| {
        let index = (selector / 3) as usize;
        let limit = limit_names.get(index).and_then(|name| limits.get(name));
        let recorded = usage_names.get(index).and_then(|name| usage.get(name));
        Ok::<_, String>(match selector % 3 {
            0 => f64::from(u8::from(limit.is_some())),
            1 => recorded.and_then(Value::as_f64).unwrap_or(f64::NAN),
            _ => limit.and_then(Value::as_f64).unwrap_or(f64::NAN),
        })
    })?;
    if any {
        Ok(json!(result != 0))
    } else {
        Ok(json!(
            result
                .checked_sub(1)
                .and_then(|index| resources::BREACH_ORDER.get(index as usize))
        ))
    }
}
