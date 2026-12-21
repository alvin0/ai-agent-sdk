use super::super::surface::field;
use super::super::surface::set;
use super::*;

#[derive(Default, Clone)]
pub(super) struct Activity {
    pub(super) calls: u64,
    pub(super) reported: u64,
    tool: String,
    hint: Option<String>,
}

impl Progress {
    pub(super) fn timeline(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let kind = text(input, "kind");
        let member = input.get("member").cloned().unwrap_or_default();
        if matches!(kind, "model-requested" | "worker-settled") {
            let (lead, current) = {
                let state = state.borrow();
                (member.as_str() == Some(&state.lead), state.current.clone())
            };
            let targeted = match current {
                Some(s) if !lead => array(&Self::targets(&s, host)?).contains(&member),
                _ => false,
            };
            if lead || targeted {
                let now = clock(host)?;
                state.borrow_mut().last_activity = now;
            }
        }
        if matches!(kind, "worker-settled" | "member-closed") {
            host("microtask", NIL)?;
        }
        Ok(NIL)
    }

    pub(super) fn activity(state: &State, input: &Value, host: &mut Effect<'_>) -> Reply {
        let member = text(input, "member");
        let kind = text(input, "kind");
        if member == state.borrow().lead {
            match kind {
                "invocation" => return Self::begin(state, &json!({}), host),
                "run-end" if !state.borrow().managed && text(input, "status") != "success" => {
                    let reason = lead_end_reason(text(input, "status"));
                    return Self::stop(state, reason, host);
                }
                "tool" => {
                    let now = clock(host)?;
                    state.borrow_mut().last_activity = now;
                }
                _ => {}
            }
        } else if kind == "settlement" {
            Self::settle(state, false, host)?;
        } else if kind == "tool" && array(&host("workers", NIL)?).contains(&json!(member)) {
            let tool =
                crate::js_json_utf16::from_units(crate::js_json_utf16::units(text(input, "name")).into_iter().take(80));
            let value = super::super::progress::path_hint(host)?;
            let hint = value.as_array().map(|units| {
                crate::js_json_utf16::from_units(units.iter().filter_map(|n| u16::try_from(n.as_u64()?).ok()))
            });
            let current = {
                let mut state = state.borrow_mut();
                let entry = state.activity.entry(member.into()).or_default();
                entry.calls += 1;
                entry.tool = tool;
                entry.hint = hint;
                state.current.clone()
            };
            if let Some(s) = current
                && array(&Self::targets(&s, host)?).contains(&json!(member))
            {
                let now = clock(host)?;
                state.borrow_mut().last_activity = now;
            }
        }
        Ok(NIL)
    }

    pub(super) fn deliver(
        state: &State,
        s: &Schedule,
        reason: Option<&str>,
        host: &mut Effect<'_>,
    ) -> Result<bool, Fault> {
        let snapshot = match host("snapshot", NIL) {
            Ok(value) => value,
            Err(_) if reason.is_some() => {
                json!({"teamId":host("teamId",NIL)?,"occurredAt":host("date",NIL)?,"members":[]})
            }
            Err(error) => return Err(error),
        };
        let targets = Self::targets(s, host)?;
        let occurred = text(&snapshot, "occurredAt");
        let mut members = Vec::new();
        let mut lines = Vec::new();
        for member in array(field(&snapshot, "members")) {
            let name = text(member, "name");
            if !array(&targets).contains(&json!(name)) {
                continue;
            }
            let mut view = member.clone();
            let end = if number(member, "activeRuns") > 0.0 {
                occurred
            } else {
                member.get("settledAt").and_then(Value::as_str).unwrap_or(occurred)
            };
            let elapsed = if let Some(start) = member.get("startedAt") {
                host("elapsed", json!([start, end]))?.as_f64()
            } else {
                Some(0.0)
            };
            let activity = state.borrow().activity.get(name).cloned();
            let calls = activity.as_ref().map_or(0, |a| a.calls - a.reported);
            let tool = activity.as_ref().map_or_else(String::new, |a| a.describe(&mut view));
            set(&mut view, "elapsedMs", json!(elapsed));
            set(&mut view, "toolCalls", json!(calls));
            let seconds = elapsed.map_or_else(|| "NaN".into(), |ms| format!("{:.0}", (ms / 1000.0).round()));
            let status = text(member, "status");
            let models = number(member, "modelCalls");
            lines.push(format!(
                "{name}: {status}, {seconds}s, {models} model calls, {calls} tools since last report{tool}"
            ));
            members.push(view);
        }
        let prefix = reason.map_or_else(
            || "Worker progress: ".into(),
            |r| format!("Progress updates stopped ({r}). "),
        );
        let lead = state.borrow().lead.clone();
        let mut event = json!({"type":"team-progress","teamId":field(&snapshot, "teamId"),"lead":lead,"scheduleId":s.id,
            "phase":if reason.is_some() {"stopped"} else {"report"},"occurredAt":occurred,
            "elapsedMs":(clock(host)?-s.budget.started).max(0.0),
                "reportsSent":s.budget.reports+u64::from(reason.is_none()),
            "targets":targets,"members":members,"text":prefix+&lines.join("; ")});
        if let Some(reason) = reason {
            set(&mut event, "reason", json!(reason));
        }
        flag(host, "emit", event)
    }
    pub(super) fn tick(state: &State, id: u64, host: &mut Effect<'_>) -> Reply {
        let s = {
            let mut state = state.borrow_mut();
            if state.ticking {
                return Ok(NIL);
            }
            let Some(s) = state.current.as_mut().filter(|s| s.id == id) else {
                return Ok(NIL);
            };
            s.next = None;
            let s = s.clone();
            state.ticking = true;
            s
        };
        if Self::report(state, &s, host).is_err() && Self::delivery_failed(state, id) {
            let _ = Self::stop(state, "delivery-failed", host);
        }
        let next = {
            let mut state = state.borrow_mut();
            state.ticking = false;
            state.current.clone().filter(|s| s.id == id)
        };
        if let Some(next) = next {
            Self::arm(state, &next, host)?;
        }
        Ok(NIL)
    }

    fn report(state: &State, s: &Schedule, host: &mut Effect<'_>) -> Reply {
        let reason = if flag(host, "closed", NIL)? {
            Some("closed")
        } else if flag(host, "aborted", json!(s.owner))? {
            Some("aborted")
        } else if !Self::lead_alive(state, host)? {
            Some("run-ended")
        } else if clock(host)? - s.budget.started >= Self::limit(state, "maxDurationMs") {
            Some("max-duration")
        } else {
            None
        };
        if let Some(reason) = reason {
            return Self::stop(state, reason, host);
        }
        if Self::settle(state, false, host)? {
            return Ok(NIL);
        }
        let targets = Self::targets(s, host)?;
        let busy = flag(host, "busy", targets)?;
        let elapsed = clock(host)? - s.admitted.max(state.borrow().last_activity);
        let threshold = (Self::limit(state, "stalledIntervals") * s.interval).max(Self::limit(state, "stallFloorMs"));
        match team_progress_report_action(busy, elapsed, threshold) {
            1 => Self::stop(state, "stalled", host),
            2 => {
                if !Self::deliver(state, s, None, host)? {
                    return Err(error("progress delivery failed"));
                }
                if !Self::current(state, s.id) {
                    return Ok(NIL);
                }
                let reports = s.budget.reports + 1;
                Self::record_delivery(state, reports);
                if reports as f64 >= Self::limit(state, "maxReports") {
                    Self::stop(state, "max-reports", host)?;
                }
                Ok(NIL)
            }
            _ => Ok(NIL),
        }
    }

    fn delivery_failed(state: &State, id: u64) -> bool {
        let limit = Self::limit(state, "maxConsecutiveFailures");
        let mut state = state.borrow_mut();
        let Some(s) = state.current.as_mut().filter(|s| s.id == id) else {
            return false;
        };
        s.failures += 1.0;
        s.failures >= limit
    }

    fn record_delivery(state: &State, reports: u64) {
        let mut state = state.borrow_mut();
        if let Some(s) = &mut state.current {
            s.budget.reports = reports;
            s.failures = 0.0;
        }
        if let Some(budget) = &mut state.budget {
            budget.reports = reports;
        }
        for activity in state.activity.values_mut() {
            activity.reported = activity.calls;
        }
    }
}

fn lead_end_reason(status: &str) -> &'static str {
    if status == "aborted" { "aborted" } else { "run-ended" }
}

impl Activity {
    fn describe(&self, view: &mut Value) -> String {
        set(view, "lastTool", json!(self.tool));
        if let Some(hint) = &self.hint {
            set(view, "argumentHint", json!(hint));
        }
        format!("; {} {}", self.tool, self.hint.as_deref().unwrap_or(""))
    }
}
