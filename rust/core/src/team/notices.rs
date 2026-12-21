use super::board::field;
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault, run_policy};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashSet};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Kind {
    Available,
    Blocked,
    Unblocked,
}

#[derive(Default)]
pub struct Notices {
    delivered: HashSet<(String, String, Kind)>,
    offers: Vec<(String, String)>,
    cursor: usize,
}

impl Notices {
    pub fn apply(
        state: &RefCell<Self>,
        op: &str,
        input: &str,
        effect: impl FnMut(&str, &str) -> Result<String, String>,
    ) -> serde_json::Result<String> {
        run_policy(op, input, effect, |op, input, host| Self::run(state, op, input, host))
    }

    pub(crate) fn run(state: &RefCell<Self>, op: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
        match op {
            "changed" => Self::changed(state, tasks(input, "before"), tasks(input, "after"), host)?,
            "closed" => Self::closed(state, input, host)?,
            _ => return Err(policy_fault("TypeError", "Unknown collaboration notice operation")),
        }
        Ok(Value::Null)
    }

    fn closed(state: &RefCell<Self>, input: &Value, host: &mut PolicyEffect<'_>) -> Result<(), Value> {
        let name = text(input, "name");
        let mut ids = Vec::new();
        state.borrow_mut().offers.retain(|(id, member)| {
            if member == name {
                ids.push(id.clone());
            }
            member != name
        });
        let tasks = tasks(input, "board");
        for id in ids {
            state
                .borrow_mut()
                .delivered
                .remove(&(String::new(), id.clone(), Kind::Available));
            if tasks
                .iter()
                .any(|task| field(task, "id") == &id && available(task, tasks))
            {
                Self::offer(state, &id, host)?;
            }
        }
        Ok(())
    }

    fn changed(
        state: &RefCell<Self>,
        before: &[Value],
        after: &[Value],
        host: &mut PolicyEffect<'_>,
    ) -> Result<(), Value> {
        for task in after {
            let id = text(task, "id");
            let previous = before.iter().find(|task| field(task, "id") == id);
            let ready = ready(task, after);
            let was_ready = previous.is_some_and(|task| self::ready(task, before));
            if text(task, "status") == "claimed"
                && let Some(owner) = field(task, "owner").as_str()
                && previous.is_some()
                && ready != was_ready
            {
                Self::notify_claimant(state, (owner, id), ready, host)?;
            }
            if text(task, "status") == "pending"
                && ready
                && !(was_ready && previous.is_some_and(|task| text(task, "status") == "pending"))
            {
                Self::offer(state, id, host)?;
            }
        }
        Ok(())
    }

    fn notify_claimant(
        state: &RefCell<Self>,
        (owner, id): (&str, &str),
        ready: bool,
        host: &mut PolicyEffect<'_>,
    ) -> Result<(), Value> {
        let (kind, detail) = if ready {
            (Kind::Unblocked, "unblocked")
        } else {
            (Kind::Blocked, "blocked")
        };
        let text = format!(
            "Shared task '{id}' is now {detail}. {}",
            "Read task_list with ids for dependencies and findings; work only when ready=true."
        );
        Self::notify(state, (owner, id, kind), &text, host).map(|_| ())
    }

    fn offer(state: &RefCell<Self>, id: &str, host: &mut PolicyEffect<'_>) -> Result<(), Value> {
        let key = (String::new(), id.to_owned(), Kind::Available);
        if state.borrow().delivered.contains(&key) {
            return Ok(());
        }
        let snapshot = host("roster", Value::Null)?;
        let lead = text(&snapshot, "lead");
        let names = field(&snapshot, "members")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|member| {
                let name = text(member, "name");
                (name != lead
                    && text(member, "status") == "idle"
                    && field(member, "local") == true
                    && !state
                        .borrow()
                        .delivered
                        .contains(&(name.to_owned(), id.to_owned(), Kind::Available)))
                .then_some(name)
            })
            .collect::<Vec<_>>();
        if names.is_empty() {
            return Ok(());
        }
        let cursor = state.borrow().cursor % names.len();
        let text = format!(
            "Shared task '{id}' is ready and unclaimed. {}",
            "Read task_list and claim with its current revision if you can help."
        );
        for (index, name) in names.iter().enumerate().cycle().skip(cursor).take(names.len()) {
            if Self::notify(state, (name, id, Kind::Available), &text, host)? {
                let mut notices = state.borrow_mut();
                notices.cursor = index + 1;
                notices.delivered.insert(key);
                notices.offers.push((id.to_owned(), (*name).to_owned()));
                break;
            }
        }
        Ok(())
    }

    fn notify(
        state: &RefCell<Self>,
        (name, id, kind): (&str, &str, Kind),
        text: &str,
        host: &mut PolicyEffect<'_>,
    ) -> Result<bool, Value> {
        let key = (name.to_owned(), id.to_owned(), kind);
        let delivered = state.borrow().delivered.contains(&key);
        if delivered || host("inject", json!({ "name": name, "text": text }))? != true {
            return Ok(false);
        }
        state.borrow_mut().delivered.insert(key);
        host("wake", json!(name))?;
        Ok(true)
    }
}

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    field(input, key).as_str().unwrap_or_default()
}

fn tasks<'a>(input: &'a Value, key: &str) -> &'a [Value] {
    field(field(input, key), "tasks").as_array().map_or(&[], Vec::as_slice)
}

fn ready(task: &Value, tasks: &[Value]) -> bool {
    field(task, "blockedBy").as_array().into_iter().flatten().all(|id| {
        tasks
            .iter()
            .any(|task| field(task, "id") == id && text(task, "status") == "completed")
    })
}

fn available(task: &Value, tasks: &[Value]) -> bool {
    text(task, "status") == "pending" && ready(task, tasks)
}
