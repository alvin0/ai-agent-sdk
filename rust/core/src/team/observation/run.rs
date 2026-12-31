use super::*;

impl Observation {
    pub(super) fn observe(state: &State, name: &str, event: &Value, host: &mut Effect<'_>) -> Reply {
        if !flag(host, "claim", NIL)? {
            return Ok(NIL);
        }
        let correlation = field(event, "correlation");
        if state.borrow_mut().member(name).is_none() {
            let mut provisional = json!({"name":name,"agentId":name,"role":"peer","status":"idle"});
            copy(correlation, &mut provisional, "conversationId");
            Self::attach(state, &provisional, true, host)?;
        }
        match (text(event, "name"), text(event, "phase")) {
            ("sdk.agent.run", "start") => Self::started(state, name, event, host),
            ("sdk.agent.run", "end") => Self::ended(state, name, event, host),
            ("sdk.model.call", "start") => Self::model_requested(state, name, correlation, host),
            ("sdk.tool.call", "end") => {
                state.borrow_mut().input(name);
                Ok(NIL)
            }
            _ => Ok(NIL),
        }
    }

    fn started(state: &State, name: &str, event: &Value, host: &mut Effect<'_>) -> Reply {
        let correlation = field(event, "correlation");
        let mut next = json!({"kind":"member-started","member":name,"runId":field(correlation, "runId")});
        copy(correlation, &mut next, "conversationId");
        {
            let mut state = state.borrow_mut();
            state.active.insert(text(correlation, "runId").into());
            let Some(member) = state.member(name) else {
                return Ok(NIL);
            };
            if same(member, correlation) {
                member.run = Some(field(correlation, "runId").clone());
                member.usage = None;
            }
            set(&mut member.view, "status", json!("running"));
            set(&mut member.view, "startedAt", field(event, "occurredAt").clone());
            let runs = number(&member.view, "runs") + 1.0;
            set(&mut member.view, "runs", json!(runs));
            let value = json!(number(&member.view, "activeRuns") + 1.0);
            set(&mut member.view, "activeRuns", value);
            set(
                &mut next,
                "activation",
                state
                    .activations
                    .remove(name)
                    .unwrap_or_else(|| json!({"source":if runs == 1.0 {"initial"} else {"follow-up"}})),
            );
        }
        Self::record(state, next, host)
    }

    fn ended(state: &State, name: &str, event: &Value, host: &mut Effect<'_>) -> Reply {
        let correlation = field(event, "correlation");
        if !state.borrow_mut().active.remove(text(correlation, "runId")) {
            return Ok(NIL);
        }
        let data = field(event, "data");
        let status = text(data, "status");
        host("runEnd", json!({"kind":"run-end","member":name,"status":status}))?;
        let duration = number(data, "durationMs");
        let usage = data.get("usage");
        let before = {
            let mut state = state.borrow_mut();
            let Some(member) = state.member(name) else {
                return Ok(NIL);
            };
            if same(member, correlation) {
                member.usage = usage.cloned();
            }
            member.view.get("usage").cloned()
        };
        let aggregate = merge_usage(before.as_ref(), usage, host)?;
        if let Some(member) = state.borrow_mut().member(name) {
            set(&mut member.view, "settledAt", field(event, "occurredAt").clone());
            if !matches!(text(&member.view, "status"), "cancelled" | "timeout") {
                set(
                    &mut member.view,
                    "status",
                    json!(match status {
                        "success" => "idle",
                        "aborted" => "cancelled",
                        "unknown" => "unknown",
                        _ => "failed",
                    }),
                );
            }
            let value = json!(number(&member.view, "durationMs") + duration);
            set(&mut member.view, "durationMs", value);
            let value = json!((number(&member.view, "activeRuns") - 1.0).max(0.0));
            set(&mut member.view, "activeRuns", value);
            if let Some(aggregate) = aggregate {
                set(&mut member.view, "usage", aggregate);
            }
        }
        let mut next = json!({"kind":"member-settled","member":name,"runId":field(correlation, "runId"),
            "durationMs":duration});
        copy(data, &mut next, "status");
        copy(data, &mut next, "usage");
        Self::record(state, next, host)
    }

    fn model_requested(state: &State, name: &str, correlation: &Value, host: &mut Effect<'_>) -> Reply {
        let wasted = {
            let mut state = state.borrow_mut();
            let Some(member) = state.member(name) else {
                return Ok(NIL);
            };
            let value = json!(number(&member.view, "modelCalls") + 1.0);
            set(&mut member.view, "modelCalls", value);
            field(&member.view, "role") == "lead"
                && same(member, correlation)
                && state.pending.take().is_some_and(|(member, reason)| {
                    member == name && matches!(reason.as_str(), "synthesis" | "settlement")
                })
                && state.last_information == Some(state.information)
        };
        if wasted {
            Self::record(
                state,
                json!({"kind":"wasted-wake","member":name,"reason":"no-new-team-information"}),
                host,
            )?;
        }
        {
            let mut state = state.borrow_mut();
            if state
                .member(name)
                .is_some_and(|m| field(&m.view, "role") == "lead" && same(m, correlation))
            {
                state.last_information = Some(state.information);
            }
        }
        let mut event = json!({"kind":"model-requested","member":name,"runId":field(correlation, "runId")});
        copy(correlation, &mut event, "conversationId");
        Self::record(state, event, host)
    }
}

fn same(member: &Member, correlation: &Value) -> bool {
    correlation.get("conversationId").is_none()
        || member.view.get("conversationId").is_none()
        || field(correlation, "conversationId") == field(&member.view, "conversationId")
}

fn merge_usage(before: Option<&Value>, next: Option<&Value>, host: &mut Effect<'_>) -> Result<Option<Value>, Fault> {
    let Some(next) = next else { return Ok(None) };
    let Some(before) = before else {
        return Ok(Some(next.clone()));
    };
    let reported = host("addUsage", json!([field(before, "reported"), field(next, "reported")]))?;
    let mut coverage = field(next, "coverage").clone();
    if let Some(values) = coverage.as_object_mut() {
        for (key, value) in values {
            *value = json!(value.as_f64().unwrap_or_default() + number(field(before, "coverage"), key));
        }
    }
    let authoritative = yes(before, "authoritative") && yes(next, "authoritative") && !yes(&reported, "overflow");
    let mut result = json!({"reported":field(&reported, "counters"),"coverage":coverage,"authoritative":authoritative});
    let estimates: Vec<_> = [before.get("estimated"), next.get("estimated")]
        .into_iter()
        .flatten()
        .collect();
    if !estimates.is_empty() {
        set(
            &mut result,
            "estimated",
            host("addUsage", json!(estimates))?
                .get("counters")
                .cloned()
                .unwrap_or_default(),
        );
    }
    if before.get("budgetTokens").is_some() || next.get("budgetTokens").is_some() {
        set(
            &mut result,
            "budgetTokens",
            json!(crate::accounting::budget::merged(
                Some(number(before, "budgetTokens")),
                Some(number(next, "budgetTokens"))
            )),
        );
    }
    Ok(Some(result))
}
