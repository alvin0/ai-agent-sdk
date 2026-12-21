use super::*;

pub(super) fn call(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    let eager = yes(input, "eager");
    let protected = yes(input, "protected");
    match op {
        "tools.list" => Ok(json!(if yes(input, "full") {
            vec!["send_input", "wait_agents", "get_agent_result"]
        } else {
            vec!["send_input"]
        })),
        "tools.resultDescription" => Ok(if eager {
            host("description", NIL)?
        } else {
            json!(COMPACT_RESULT_DESCRIPTION)
        }),
        "tools.send" => Ok(send(eager, protected, yes(input, "full"))),
        "tools.wait" => Ok(wait(eager)),
        "tools.spawn" => spawn(eager, host),
        "tools.progress" => Ok(progress()),
        "tools.close" => Ok(close(protected)),
        "tools.parse" => parse(input, host),
        "tools.lead" => lead(input, host),
        "tools.render" => {
            let text = if input == &Value::Bool(true) {
                json!("null")
            } else {
                host("stringify", NIL)?
            };
            Ok(json!([{"type":"text","text":text}]))
        }
        "tools.spawned" => {
            let status = match text(input, "status") {
                "pending" => "running",
                "closed" => "failed",
                status => status,
            };
            let mut result = json!({"target":field(input, "name"),"status":status});
            for field in ["guidance", "error"] {
                if let Some(value) = input.get(field) {
                    set(&mut result, field, value.clone());
                }
            }
            Ok(result)
        }
        "tools.closeRoute" => close_route(input, host),
        "tools.waitResult" => {
            let mut result = json!({"results":field(input, "results"),"timed_out":field(input, "timedOut")});
            if yes(input, "interrupted") {
                set(&mut result, "interrupted", json!(true));
            }
            Ok(result)
        }
        _ => Err(error("Unknown managed tool operation")),
    }
}

pub(in crate::team) const COMPACT_RESULT_DESCRIPTION: &str =
    "Read retained output again (6 KiB default, 16 KiB max). Continue page.nextOffset with the same field.";

pub(super) fn schema(properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({"type":"object","properties":properties});
    if !required.is_empty() {
        set(&mut schema, "required", json!(required));
    }
    set(&mut schema, "additionalProperties", json!(false));
    schema
}

pub(in crate::team) fn send(eager: bool, protected: bool, full: bool) -> Value {
    let description = if full {
        let base = if eager {
            "Queue a worker task; send context to the lead. Use wait_agents for new results."
        } else {
            "Queue worker work or send lead context. Returns acceptance, not result."
        };
        let suffix = if protected {
            " Unfinished work is protected by the host."
        } else {
            " Set interrupt=true to stop current work and redirect it."
        };
        format!("{base}{suffix}")
    } else if eager {
        "Send context to another agent, other than yourself. Return your final answer to finish your task.".into()
    } else {
        "Send context to another agent. Finish with your final answer.".into()
    };
    let mut fields = json!({"target":{"type":"string",
        "description":"Id returned by spawn_agent, or the lead id for context."},
        "message":{"type":"string"}});
    if full && !protected {
        set(
            &mut fields,
            "interrupt",
            json!({"type":"boolean","description":
            if eager {"Stop current work first. Defaults to false."} else {"Stop current work first; default false."}}),
        );
    }
    json!({"name":"send_input","budgetExempt":true,"description":description,
        "parameters":schema(fields,&["target","message"])})
}

pub(in crate::team) fn wait(eager: bool) -> Value {
    let description = if eager {
        concat!(
            "Join all selected workers and return new results, excluding prior notices and waits. ",
            "Omit targets for all workers. Returns when all selected workers settle, on timeout, or user interruption.",
        )
    } else {
        concat!(
            "Join selected workers (default all); return only new results. ",
            "Stops on settlement, timeout or user interruption."
        )
    };
    let timeout = if eager {
        "Maximum wait in milliseconds; bounded by host limits."
    } else {
        "Milliseconds, capped by host."
    };
    json!({"name":"wait_agents","budgetExempt":true,"description":description,"parameters":schema(json!({
        "targets":{"type":"array","items":{"type":"string"},"minItems":1,"description":"Ids returned by spawn_agent."},
        "timeout_ms":{"type":"number","description":timeout},
    }),&[])})
}

fn spawn(eager: bool, host: &mut Effect<'_>) -> Reply {
    Ok(spawn_metadata(eager, host("roles", NIL)?))
}

pub(in crate::team) fn spawn_metadata(eager: bool, roles: Value) -> Value {
    let description = if eager {
        concat!(
            "Delegate one worthwhile side task or fresh-context check. ",
            "Brief objective, output, writes and verification. ",
            "Keep blockers local; do not redo work. Returns a target; results are pushed automatically.",
        )
    } else {
        concat!(
            "Delegate one worthwhile side task or fresh-context check; small tasks stay local. ",
            "Returns target; results pushed."
        )
    };
    let task = if eager {
        "Task and requested output."
    } else {
        "Objective, output, scope, verification."
    };
    let context = if eager {
        concat!(
            "fresh: only the task; include everything needed. ",
            "fork: inherits the completed conversation; state only what is new."
        )
    } else {
        "fresh: self-contained task. fork: copies completed turns, not this turn."
    };
    let writes = if eager {
        "Disjoint workspace write scope; omit for read-only."
    } else {
        "Disjoint relative write scopes; omit for read-only. No permission grant."
    };
    let depends = if eager {
        "Producer targets to join before starting."
    } else {
        "Existing producer targets; start after settlement."
    };
    let mut fields = json!({"task":{"type":"string","description":task},
        "context":{"type":"string","enum":["fresh","fork"],"description":context},
        "writes":{"type":"array","items":{"type":"string"},"description":writes},
        "dependsOn":{"type":"array","items":{"type":"string"},"description":depends}});
    if let (Some(out), Value::Object(roles)) = (fields.as_object_mut(), roles) {
        out.extend(roles);
    }
    json!({"name":"spawn_agent","description":description,"parameters":schema(fields,&["task"])})
}

pub(in crate::team) fn close(protected: bool) -> Value {
    let description = if protected {
        "Close a finished worker. Unfinished work is protected by the host."
    } else {
        "Close a worker. This cancels unfinished work."
    };
    json!({"name":"close_agent","budgetExempt":true,"description":description,"parameters":schema(json!({
        "target":{"type":"string","description":"Id returned by spawn_agent."},
    }),&["target"])})
}

fn lead(input: &Value, host: &mut Effect<'_>) -> Reply {
    host("validate", NIL)?;
    if !flag(host, "progressive", NIL)? {
        let legacy = host("legacy", NIL)?;
        return Ok(json!(crate::team::managed_prompt::eager_guidance(
            legacy.as_str().unwrap_or_default()
        )));
    }
    Ok(json!(crate::team::prompt::progressive_lead(
        field(input, "mode") == "explicit",
        yes(input, "manual"),
    )))
}

fn parse(input: &Value, host: &mut Effect<'_>) -> Reply {
    let kind = text(input, "kind");
    let fields: &[&str] = match kind {
        "send_input" if yes(input, "full") => &["target", "message", "interrupt"],
        "send_input" => &["target", "message"],
        "wait_agents" => &["targets", "timeout_ms", "timeoutMs"],
        _ => &["target"],
    };
    let fail = |message: String| Fault::new("TypeError", message);
    if !yes(input, "object") {
        return Err(fail(format!("{kind} arguments must be an object")));
    }
    if array(&host("keys", NIL)?)
        .iter()
        .any(|key| !fields.contains(&key.as_str().unwrap_or_default()))
    {
        return Err(fail(format!("unknown {kind} field")));
    }
    if kind == "wait_agents" {
        return parse_wait(host);
    }
    let interrupt = if kind == "send_input" {
        let v = host("interrupt", NIL)?;
        if !v.is_null() && !v.is_boolean() {
            return Err(fail("interrupt must be a boolean".into()));
        }
        v == true
    } else {
        false
    };
    let target = validate("name", "A2A member name", &host("field", json!("target"))?)?;
    if kind != "send_input" {
        return Ok(json!({"target":target}));
    }
    if field(input, "sender") == &target {
        return Err(fail("cannot send_input to yourself".into()));
    }
    let message = validate("text", "message", &host("field", json!("message"))?)?;
    Ok(json!({"target":target,"message":message,"interrupt":interrupt}))
}

pub(super) fn validate(kind: &str, label: &str, value: &Value) -> Reply {
    super::super::validation::validate(&json!({"kind":kind,"label":label,"value":value}))
}

fn close_route(input: &Value, host: &mut Effect<'_>) -> Reply {
    let protected = yes(input, "protected");
    let target = text(input, "target");
    let info = host("worker", json!(target))?;
    if info.is_null() {
        return Err(unknown(target));
    }
    let busy = protected
        && (flag(host, "busy", json!(target))?
            || matches!(info.as_str(), Some("pending" | "running"))
            || flag(host, "running", NIL)?);
    Ok(if busy {
        json!({"target":target,"closed":false,"status":"running","error":"Wait for this worker to finish."})
    } else {
        NIL
    })
}

fn parse_wait(host: &mut Effect<'_>) -> Reply {
    let fail = |message: String| Fault::new("TypeError", message);
    let targets = host("field", json!("targets"))?;
    let fallback = targets.is_null();
    let targets = if fallback { host("targets", NIL)? } else { targets };
    let list = array(&targets);
    if list.is_empty() {
        if fallback && flag(host, "missingTargets", NIL)? {
            return Ok(json!({"targets":[]}));
        }
        return Err(fail("wait_agents targets must be a non-empty array".into()));
    }
    for (index, name) in list.iter().enumerate() {
        validate("name", "A2A member name", name)?;
        if list.iter().take(index).any(|old| old == name) {
            return Err(fail("wait_agents targets must be unique".into()));
        }
    }
    let mut result = json!({"targets":targets});
    let timeout = host("timeout", NIL)?;
    if field(&timeout, "present") == true {
        if field(&timeout, "number") != true {
            return Err(fail("wait_agents timeoutMs must be a number".into()));
        }
        set(&mut result, "timeoutMs", field(&timeout, "value").clone());
    }
    Ok(result)
}

pub(in crate::team) fn progress() -> Value {
    json!({
        "name":"progress_updates",
        "description":concat!(
            "Send periodic worker status to the user without model calls. ",
            "Omit targets to follow all current and future workers until run ends. ",
            "Changes replace; stop:true cancels.",
        ),
        "parameters":schema(json!({
            "interval_ms":{"type":"integer","minimum":1},
            "targets":{"type":"array","items":{"type":"string"},"minItems":1},
            "stop":{"type":"boolean"},
        }),&[]),
    })
}
