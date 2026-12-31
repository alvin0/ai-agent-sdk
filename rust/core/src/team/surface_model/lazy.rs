use super::*;

#[derive(Default)]
pub(super) struct Disclosure {
    visible: bool,
    guidance: bool,
}

pub(super) fn call(state: &State, op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    match op {
        "lazy.disclose" => {
            state.borrow_mut().disclosure.visible = true;
            Ok(NIL)
        }
        "lazy.progressive" => Ok(json!(
            !crate::team::managed_catalog::disclosure(yes(input, "legacy"), yes(input, "eager")).eager
                && !yes(input, "collaboration")
                && !flag(host, "limit", NIL)?
        )),
        "lazy.guidance" | "lazy.take" => {
            let take = op == "lazy.take";
            if take && !state.borrow().disclosure.visible {
                return Ok(NIL);
            }
            let result = guidance(state, input, host)?;
            if take {
                state.borrow_mut().disclosure.guidance = true;
            }
            Ok(result)
        }
        "lazy.visible" => {
            let visible = disclose(state, host)?;
            Ok(json!(visible || !deferred(text(input, "name"), yes(input, "lazy"))))
        }
        "lazy.order" => order(state, input, host),
        "lazy.history" => history(input, host),
        _ => Err(error("Unknown team tool disclosure operation")),
    }
}

fn guidance(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
    if !flag(host, "progressive", NIL)? || state.borrow().disclosure.guidance {
        return Ok(NIL);
    }
    let full = host("guidance", NIL)?;
    let text = full.as_str().unwrap_or_default();
    let end = format!(" {}", crate::team::guidance_text::PROGRESS_GUIDANCE);
    Ok(json!(if yes(input, "disabled") {
        text.strip_suffix(end.as_str()).unwrap_or(text)
    } else {
        text
    }))
}

fn disclose(state: &State, host: &mut Effect<'_>) -> Result<bool, Fault> {
    let visible = state.borrow().disclosure.visible;
    if !visible && flag(host, "prior", NIL)? {
        state.borrow_mut().disclosure.visible = true;
    }
    Ok(state.borrow().disclosure.visible)
}

fn deferred(name: &str, lazy: bool) -> bool {
    name == "progress_updates"
        || lazy && matches!(name, "close_agent" | "send_input" | "wait_agents" | "get_agent_result")
}

fn order(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
    let mut first = Vec::new();
    let mut second = Vec::new();
    let mut last = Vec::new();
    for (index, name) in array(field(input, "names")).iter().enumerate() {
        match name.as_str().unwrap_or_default() {
            "progress_updates" => last.push(index),
            name if deferred(name, yes(input, "lazy")) => second.push(index),
            _ => first.push(index),
        }
    }
    if disclose(state, host)? {
        first.extend(second);
        first.extend(last);
    }
    Ok(json!(first))
}

fn history(input: &Value, host: &mut Effect<'_>) -> Reply {
    let mut spawns = Map::new();
    for index in 0..input.as_u64().unwrap_or_default() {
        let event = host("event", json!(index))?;
        let call = text(&event, "callId");
        match text(&event, "kind") {
            "tool-call" if matches!(text(&event, "name"), "spawn_agent" | "spawn_agents") => {
                spawns.insert(call.into(), field(&event, "name").clone());
            }
            "tool-result"
                if spawns.contains_key(call)
                    && !flag(host, "failed", json!(index))?
                    && (spawns.get(call).is_some_and(|kind| kind == "spawn_agent")
                        || flag(host, "batch", json!(index))?) =>
            {
                return Ok(json!(true));
            }
            _ => {}
        }
    }
    Ok(json!(false))
}
