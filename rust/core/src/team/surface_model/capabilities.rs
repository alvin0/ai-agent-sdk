use super::*;

const EXCLUDED: &[&str] = &[
    "list_agents",
    "send_message",
    "followup_task",
    "submit_result",
    "request_user_input",
    "spawn_agent",
    "spawn_agents",
    "close_agent",
    "send_input",
    "wait_agents",
    "get_agent_result",
    "progress_updates",
    "request_user_input_async",
    "ask_user",
];
pub(crate) fn worker_access_name(name: &str, lead_only: bool) -> bool {
    !lead_only && !EXCLUDED.contains(&name)
}

pub(crate) fn worker_code_access(inherit: bool, present: bool, excluded: bool) -> bool {
    inherit && present && !excluded
}

pub(crate) fn missing_worker_guards(interceptors: bool, approvals: bool, hooks: bool) -> Option<String> {
    let missing = [
        (interceptors, "interceptors"),
        (approvals, "approvals"),
        (hooks, "tool lifecycle hooks"),
    ];
    if !missing.iter().any(|(absent, _)| *absent) {
        return None;
    }
    let label = missing
        .into_iter()
        .filter_map(|(absent, name)| absent.then_some(name))
        .collect::<Vec<_>>()
        .join(" and ");
    Some(format!(
        concat!(
            "managed worker tool inheritance requires the lead's same {}; ",
            "configure those workerSessionOptions explicitly, set inheritLeadTools: false, ",
            "or supply worker tools/template/factory with its own policy"
        ),
        label
    ))
}

fn spawn(name: &Value) -> bool {
    name == "spawn_agent" || name == "spawn_agents"
}

pub(super) fn call(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    match op {
        "cap.limit" | "cap.depth" | "cap.filter" => {
            let depth = super::super::prompt::depth(input)?;
            if op == "cap.depth" {
                return Ok(depth);
            }
            let limit = number(&depth, "depth") + f64::from(yes(input, "child")) >= number(&depth, "maxDepth");
            if op == "cap.limit" {
                return Ok(json!(limit));
            }
            Ok(if limit {
                json!(
                    array(&host("names", NIL)?)
                        .iter()
                        .enumerate()
                        .filter_map(|(index, name)| (!spawn(name)).then_some(index))
                        .collect::<Vec<_>>()
                )
            } else {
                NIL
            })
        }
        "cap.list" => {
            let names = host("catalog", NIL)?;
            if names.is_null() {
                return Ok(NIL);
            }
            for name in array(&names) {
                host("lookup", name.clone())?;
            }
            Ok(json!(true))
        }
        "cap.code" => Ok(json!(worker_code_access(
            yes(input, "inherit"),
            yes(input, "present"),
            array(field(input, "excluded")).contains(field(input, "name")),
        ))),
        "cap.worker" | "cap.assert" => worker(op, input, host),
        _ => Err(error("Unknown worker capability operation")),
    }
}

fn inherited(input: &Value, host: &mut Effect<'_>) -> Reply {
    if !yes(input, "inherit") {
        return Ok(json!([]));
    }
    let tools = host("inherit", NIL)?;
    let mut names = Vec::new();
    for (index, name) in array(&tools).iter().enumerate() {
        if worker_access_name(
            name.as_str().unwrap_or_default(),
            array(field(input, "excluded")).contains(name),
        ) && !flag(host, "awaitsPerson", json!(index))?
        {
            names.push(name.clone());
            host("select", json!(index))?;
        }
    }
    let inherited = !names.is_empty() || (!yes(input, "noCode") && flag(host, "code", NIL)?);
    if inherited
        && let Some(message) = missing_worker_guards(
            flag(host, "interceptors", NIL)?,
            flag(host, "approvals", NIL)?,
            flag(host, "hooks", NIL)?,
        )
    {
        return Err(error(message));
    }
    Ok(json!(names))
}

fn worker(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    let own = yes(input, "own");
    let supplied = yes(input, "override");
    if op == "cap.assert" && (own || supplied || yes(input, "factory")) {
        return Ok(NIL);
    }
    let candidates = if supplied {
        host("override", NIL)?
    } else if own {
        host("definition", NIL)?
    } else {
        inherited(input, host)?
    };
    if op == "cap.assert" {
        return Ok(NIL);
    }
    let depth = super::super::prompt::depth(input)?;
    let limit = number(&depth, "depth") + 1.0 >= number(&depth, "maxDepth");
    let mut unique = Map::new();
    for (index, name) in array(&candidates).iter().enumerate() {
        unique.insert(name.as_str().unwrap_or_default().into(), json!(index));
    }
    let allowed = input.get("allowed").map(array);
    Ok(json!(
        unique
            .into_iter()
            .filter_map(|(name, index)| (!(limit && spawn(&json!(name)))
                && allowed.is_none_or(|values| values.contains(&json!(name))))
            .then_some(index))
            .collect::<Vec<_>>()
    ))
}
