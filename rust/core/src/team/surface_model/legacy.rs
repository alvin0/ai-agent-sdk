use super::*;

pub(super) fn call(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    match op {
        "legacy.spawn" => Ok(spawn_metadata(host("roles", NIL)?)),
        "legacy.close" => Ok(close(yes(input, "protected"))),
        "legacy.closeResult" => close_result(input, host),
        "legacy.role" => Ok(roles(input)),
        "legacy.lead" => lead(input, host),
        "legacy.strategy" => strategy(input, host).map(|prompt| json!(prompt)),
        _ => Err(error("Unknown legacy team model operation")),
    }
}

fn strategy(input: &Value, host: &mut Effect<'_>) -> Result<String, Fault> {
    let mode = input
        .get("mode")
        .map_or("proactive", |mode| mode.as_str().unwrap_or_default());
    let prefix = match mode {
        "explicit" => concat!(
            "Delegate only when the user or host instructions explicitly ask ",
            "for agents, delegation, or parallel work."
        ),
        "proactive" => "Default to doing the work directly; use the team when its benefit outweighs coordination cost.",
        _ => return Err(Fault::new("TypeError", "invalid managed delegationMode")),
    };
    let guidance = host("strategy", NIL)?;
    Ok(format!("{prefix} {}", guidance.as_str().unwrap_or_default()))
}

fn lead(input: &Value, host: &mut Effect<'_>) -> Reply {
    let mut strategy = strategy(input, host)?;
    if yes(input, "collaboration") {
        strategy = strategy.replacen(
            "Keep coordination in the parent.",
            "Coordinate shared work through the task board and bounded peer messages.",
            1,
        );
    }
    let at_limit = flag(host, "limit", NIL)?;
    if at_limit {
        strategy = concat!(
            "Delegation depth limit reached. Do the work directly; do not spawn agents. ",
            "Stay responsive to user updates. Review worker reports, resolve gaps, and synthesize the ",
            "caller-requested result in the requested format. Wait sparingly when a result blocks your next step; ",
            "do not busy-poll status or repeat short waits.",
        )
        .into();
    }
    let runtime = host("runtime", NIL)?;
    let worker = if at_limit {
        ""
    } else {
        concat!(
            " Use spawn_agent for one worthwhile task; spawn_agents for justified fan-out. ",
            "Overflow queues FIFO within host limits; capacity is a limit, not a target.",
        )
    };
    let end = if yes(input, "manual") {
        "Use wait_agents when blocked on a worker result; the host controls later turns."
    } else {
        concat!(
            "When only waiting remains, end your turn instead of polling; ",
            "managed coordination collects worker reports ",
            "and continues synthesis. Do not present a final answer before needed reports arrive.",
        )
    };
    let runtime = runtime.as_str().unwrap_or_default();
    Ok(json!(format!("{strategy} {runtime}{worker} {end}")))
}

pub(in crate::team) fn spawn_metadata(roles: Value) -> Value {
    let description = concat!(
        "Delegate one worthwhile side task or fresh-context check; do small or sequential tasks directly. ",
        "Brief: objective, expected output, write scope, verification. Use disjoint write sets. ",
        "Continue your own non-overlapping work; do not redo theirs. ",
        "Returns a worker address and status, not a final report. Reports are injected automatically; ",
        "use get_agent_result for retained pages or wait_agents when blocked. Synthesize the result before answering.",
    );
    let mut fields = json!({
        "name":{"type":"string","description":"Optional unique worker address; omitted generates worker_N."},
        "task":{"type":"string","description":"Task and any output contract assigned to the worker."},
        "specialty":{"type":"string","description":"Optional worker role or domain specialization."},
        "context":{"type":"string","enum":["fresh","fork"],
            "description":"fresh starts from the task; fork also copies the completed lead conversation."},
        "dependsOn":{"type":"array","items":{"type":"string"},"description":concat!(
            "Names of workers that must finish before this one starts.",
            " The worker is created now and held until they do, then given what they",
            " produced. Register the producers first; a dependency cannot name a",
            " future or still-preparing worker. Failed producers also release dependents with failure status.",
        )},
        "writes":{"type":"array","items":{"type":"string"},"description":concat!(
            "Workspace-relative scheduling scopes. Overlaps are rejected, warned or allowed",
            " according to host writeScopePolicy. This is not filesystem authorization.",
            " Omit when no writes are declared; placeholder paths claim real scopes.",
        )},
    });
    if let (Some(out), Value::Object(roles)) = (fields.as_object_mut(), roles) {
        out.extend(roles);
    }
    json!({"name":"spawn_agent","description":description,"parameters":tools::schema(fields,&["task"])})
}

pub(in crate::team) fn close(protected: bool) -> Value {
    let setting = if protected {
        "The host requires worker reports: you cannot cancel unfinished workers. Wait for their result."
    } else {
        "Set cancelRunning: true only to deliberately abandon unfinished work and cancel it."
    };
    let prefix = concat!(
        "Cancel unfinished work or remove a worker you no longer need. ",
        "Finished workers release slots automatically; closing removes their retained address. ",
        "A running or pending worker is kept alive by default so it can finish its final report. ",
    );
    let description = format!("{prefix}{setting} Returns the status it held before closing.");
    let fields = json!({
        "name":{"type":"string","description":"Worker address returned by spawn_agent."},
        "cancelRunning":{"type":"boolean","description":"Explicitly cancel an unfinished worker. Defaults to false."},
    });
    let parameters = tools::schema(fields, &["name"]);
    json!({"name":"close_agent","budgetExempt":true,"description":description,"parameters":parameters})
}

fn close_result(input: &Value, host: &mut Effect<'_>) -> Reply {
    let protected = yes(input, "protected");
    let worker = field(input, "worker");
    let status = text(input, "status");
    if status.is_empty() || (!protected && yes(input, "cancelRunning")) {
        return Ok(NIL);
    }
    if !matches!(status, "pending" | "running") && !flag(host, "running", NIL)? {
        return Ok(NIL);
    }
    let base = concat!(
        "The worker has not finished its final report. ",
        "Use wait_agents and read its completed result before closing."
    );
    let suffix = if protected {
        " Model cancellation is disabled by the host."
    } else {
        " To deliberately abandon this work, call close_agent with cancelRunning: true."
    };
    let status = if status == "pending" { "pending" } else { "running" };
    Ok(json!({"worker":worker,"closed":false,"status":status,"instruction":format!("{base}{suffix}")}))
}

fn roles(input: &Value) -> Value {
    if array(input).is_empty() {
        return json!({});
    }
    let mut names = Vec::new();
    let mut lines = Vec::new();
    for entry in array(input) {
        let Some([name, role]) = field_pair(entry) else {
            continue;
        };
        names.push(name);
        let description = text(role, "description");
        let mut line = format!("- {}: {description}", text(role, "name"));
        if let Some(context) = role.get("context").and_then(Value::as_str) {
            line.push_str(&format!(" Context: {context}."));
        }
        if let Some(when) = role.get("whenToUse").and_then(Value::as_str) {
            line.push_str(&format!(" Use when: {when}"));
        }
        lines.push(line);
    }
    let description = format!("Which kind of worker this is.\n{}", lines.join("\n"));
    json!({"role":{"type":"string","enum":names,"description":description}})
}

fn field_pair(value: &Value) -> Option<&[Value; 2]> {
    array(value).try_into().ok()
}
