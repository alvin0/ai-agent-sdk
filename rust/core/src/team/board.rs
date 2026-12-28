use crate::{
    interop::{check_task_graph, task_edit},
    io::bridge::{PolicyResult, policy_fault},
    js_json_utf16,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    id: String,
    revision: u64,
    title: String,
    status: Status,
    blocked_by: Vec<String>,
    notes: String,
    result: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Pending,
    Claimed,
    Completed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    max_tasks: u64,
    max_task_bytes: u64,
    max_board_bytes: u64,
}

#[derive(Default)]
pub struct Board {
    tasks: Vec<Task>,
    prepared: Option<Vec<Task>>,
    limits: Option<Limits>,
}

impl Board {
    pub(crate) fn discard(&mut self) {
        self.prepared = None;
    }

    pub fn apply(&mut self, operation: &str, input: &Value) -> PolicyResult {
        match operation {
            "configure" => self.configure(input),
            "prepare" => self.prepare(input),
            "commit" => {
                let Some(tasks) = self.prepared.take() else {
                    return Err(policy_fault("Error", "No prepared task board change"));
                };
                self.tasks = tasks;
                Ok(Value::Null)
            }
            "list" => Ok(self.list(input)),
            "snapshot" => Ok(json!({ "tasks": self.tasks })),
            _ => Err(policy_fault("TypeError", "Unknown task board operation")),
        }
    }

    fn configure(&mut self, input: &Value) -> PolicyResult {
        let limits = ["maxTasks", "maxTaskBytes", "maxBoardBytes"]
            .into_iter()
            .map(|key| {
                let default = match key {
                    "maxTasks" => 128,
                    "maxTaskBytes" => 16 * 1024,
                    _ => 1024 * 1024,
                };
                let value = field(input, key);
                let limit = if value.is_null() {
                    default
                } else {
                    positive(value, &format!("collaboration.{key}"))?
                };
                Ok((key.to_owned(), json!(limit)))
            })
            .collect::<Result<serde_json::Map<_, _>, Value>>()?;
        self.limits = Some(
            serde_json::from_value(Value::Object(limits))
                .map_err(|error| policy_fault("TypeError", error.to_string()))?,
        );
        Ok(Value::Null)
    }

    fn prepare(&mut self, request: &Value) -> PolicyResult {
        self.prepared = None;
        let limits = self
            .limits
            .as_ref()
            .ok_or_else(|| policy_fault("Error", "Task board is not configured"))?;
        let input = field(request, "input");
        let create = field(request, "create") == &Value::Bool(true);
        if create && self.tasks.len() as u64 >= limits.max_tasks {
            return Err(limit("task board capacity reached"));
        }
        let index = if create { None } else { Some(self.lookup(input)?) };
        let task = if let Some(previous) = index.and_then(|index| self.tasks.get(index)) {
            edit(previous, input, request, &self.tasks)?
        } else {
            let task = new_task(input)?;
            if self.tasks.iter().any(|existing| existing.id == task.id) {
                return Err(task_error(
                    "TEAM_TASK_ALREADY_EXISTS",
                    format!("task '{}' already exists", task.id),
                ));
            }
            task
        };
        if size(&json!(task)) > limits.max_task_bytes {
            return Err(limit("task byte limit exceeded"));
        }
        let mut tasks = self.tasks.clone();
        if let Some(slot) = index.and_then(|index| tasks.get_mut(index)) {
            *slot = task.clone();
        } else {
            tasks.push(task.clone());
        }
        if create {
            validate_graph(&tasks)?;
        }
        if tasks
            .iter()
            .any(|task| task.status == Status::Completed && !ready(task, &tasks))
        {
            return Err(task_error(
                "TEAM_TASK_BLOCKED",
                "completed tasks must have completed dependencies",
            ));
        }
        let after = json!({ "tasks": tasks });
        if size(&after) > limits.max_board_bytes {
            return Err(limit("task board byte limit exceeded"));
        }
        let result = view(&task, &tasks, false);
        self.prepared = Some(tasks);
        Ok(json!({ "after": after, "task": task, "result": result }))
    }

    fn lookup(&self, input: &Value) -> Result<usize, Value> {
        let id = bounded(field(input, "id"), "task id", 128)?;
        self.tasks
            .iter()
            .position(|task| task.id == id)
            .ok_or_else(|| task_error("TEAM_TASK_NOT_FOUND", format!("unknown task '{id}'")))
    }

    fn list(&self, input: &Value) -> Value {
        let ids = field(input, "ids").as_array();
        let status = field(input, "status").as_str();
        let compact = field(input, "compact") == &Value::Bool(true) && ids.is_none();
        Value::Array(
            self.tasks
                .iter()
                .filter(|task| {
                    ids.is_none_or(|ids| ids.iter().any(|id| id == &task.id))
                        && status.is_none_or(|status| json!(task.status) == status)
                })
                .map(|task| view(task, &self.tasks, compact))
                .collect(),
        )
    }
}

fn new_task(input: &Value) -> Result<Task, Value> {
    Ok(Task {
        id: bounded(field(input, "id"), "task id", 128)?,
        revision: 1,
        title: bounded(field(input, "title"), "task title", 1024)?,
        status: Status::Pending,
        owner: None,
        blocked_by: blockers(field(input, "blockedBy"))?,
        notes: text_or_empty(field(input, "notes"), "notes")?,
        result: String::new(),
    })
}

fn blockers(value: &Value) -> Result<Vec<String>, Value> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let values = value
        .as_array()
        .ok_or_else(|| policy_fault("TypeError", "task dependencies must be arrays"))?;
    if values.len() > 128 {
        return Err(policy_fault(
            "TypeError",
            "task dependencies are limited to 128 entries",
        ));
    }
    let blockers = values
        .iter()
        .map(|id| bounded(id, "task id", 128))
        .collect::<Result<Vec<_>, _>>()?;
    if blockers.iter().collect::<HashSet<_>>().len() != blockers.len() {
        return Err(policy_fault("TypeError", "task dependencies must be unique"));
    }
    Ok(blockers)
}

fn edit(task: &Task, input: &Value, request: &Value, tasks: &[Task]) -> Result<Task, Value> {
    let revision = positive(field(input, "expectedRevision"), "expectedRevision")?;
    let actor = field(request, "actor").as_str().unwrap_or_default();
    let lead = field(request, "lead").as_str() == Some(actor);
    let action = field(input, "action").as_str().unwrap_or_default();
    let action_code = match action {
        "claim" => 0,
        "release" => 1,
        "complete" => 2,
        "reopen" => 3,
        "annotate" => 4,
        _ => 5,
    };
    let current = revision == task.revision;
    let owner = task.owner.as_deref().is_none_or(|owner| owner == actor);
    let completed_dependent = current
        && lead
        && action == "reopen"
        && tasks
            .iter()
            .any(|other| other.status == Status::Completed && other.blocked_by.contains(&task.id));
    let facts = u32::from(current)
        | (u32::from(lead) << 1)
        | (u32::from(owner) << 2)
        | (u32::from(current && action == "complete" && ready(task, tasks)) << 3)
        | (u32::from(completed_dependent) << 4);

    let mut next = task.clone();
    match task_edit(action_code, task.status as u32, facts) {
        8 => {
            next.status = Status::Claimed;
            next.owner = Some(actor.to_owned());
        }
        9 => {
            next.status = Status::Pending;
            next.owner = None;
        }
        10 => {
            next.status = Status::Completed;
            next.result = text_or_empty(field(input, "result"), "result")?;
        }
        11 => {
            next.status = Status::Pending;
            next.owner = None;
            next.result.clear();
        }
        12 => next.notes = text(field(input, "notes"), "notes")?,
        rejected => return Err(edit_error(task, action, rejected)),
    }
    next.revision += 1;
    if let Some(notes) = input.get("notes") {
        next.notes = text(notes, "notes")?;
    }
    Ok(next)
}

fn edit_error(task: &Task, action: &str, issue: u32) -> Value {
    match issue {
        1 => task_error(
            "TEAM_TASK_STALE_REVISION",
            format!("stale task '{}'; current revision is {}", task.id, task.revision),
        ),
        2 => task_error(
            "TEAM_TASK_UNAUTHORIZED",
            format!("task '{}' requires its owner or lead", task.id),
        ),
        3 => task_error("TEAM_TASK_BLOCKED", "blocked tasks cannot complete"),
        4 => task_error("TEAM_TASK_UNAUTHORIZED", "only the lead can reopen completed tasks"),
        5 => task_error("TEAM_TASK_HAS_DEPENDENTS", "reopen completed dependents first"),
        6 => task_error("TEAM_TASK_ALREADY_CLAIMED", "task must be pending"),
        7 => task_error(
            "TEAM_TASK_INVALID_TRANSITION",
            match action {
                "release" => "only claimed tasks can be released",
                "complete" => "only claimed tasks can complete",
                _ => "only completed tasks can reopen",
            },
        ),
        _ => policy_fault("TypeError", "unknown task action"),
    }
}

fn validate_graph(tasks: &[Task]) -> Result<(), Value> {
    let ids: HashMap<_, _> = tasks
        .iter()
        .enumerate()
        .filter_map(|(index, task)| Some((task.id.as_str(), u32::try_from(index).ok()?)))
        .collect();
    let mut offsets = vec![0];
    let mut names = Vec::new();
    let mut blockers = Vec::new();
    for task in tasks {
        for name in &task.blocked_by {
            names.push(name);
            blockers.push(ids.get(name.as_str()).copied().unwrap_or(u32::MAX));
        }
        offsets.push(u32::try_from(blockers.len()).map_err(|_| limit("task board capacity reached"))?);
    }
    let issue = check_task_graph(&offsets, &blockers).map_err(|error| policy_fault("Error", error.to_string()))?;
    if issue > 0.0
        && let Some((task, _)) = tasks.iter().zip(1_u32..).find(|(_, n)| f64::from(*n) == issue)
    {
        return Err(task_error(
            "TEAM_TASK_DEPENDENCY_CYCLE",
            format!("task dependency cycle at '{}'", task.id),
        ));
    }
    if issue < 0.0
        && let Some((name, _)) = names.iter().zip(1_u32..).find(|(_, n)| -f64::from(*n) == issue)
    {
        return Err(task_error("TEAM_TASK_NOT_FOUND", format!("missing blocker '{name}'")));
    }
    Ok(())
}

fn ready(task: &Task, tasks: &[Task]) -> bool {
    task.blocked_by.iter().all(|id| {
        tasks
            .iter()
            .any(|other| &other.id == id && other.status == Status::Completed)
    })
}

fn view(task: &Task, tasks: &[Task], compact: bool) -> Value {
    let mut value = json!(task);
    if let Some(fields) = value.as_object_mut() {
        if compact {
            fields.shift_remove("notes");
            fields.shift_remove("result");
        }
        fields.insert("ready".into(), json!(ready(task, tasks)));
    }
    value
}

pub(super) fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn size(value: &Value) -> u64 {
    js_json_utf16::decode_with(value.to_string(), false).len() as u64
}

fn bounded(value: &Value, label: &str, limit: u64) -> Result<String, Value> {
    validate("text", value, label, Some(limit)).map(|_| value.as_str().unwrap_or_default().to_owned())
}

fn positive(value: &Value, label: &str) -> Result<u64, Value> {
    validate("positive", value, label, None).map(|_| value.as_u64().unwrap_or_default())
}

fn validate(kind: &str, value: &Value, label: &str, limit: Option<u64>) -> PolicyResult {
    super::validation::validate(&json!({ "kind": kind, "value": value, "label": label, "limit": limit }))
        .map_err(|error| policy_fault(error.name, error.message))
}

fn text(value: &Value, label: &str) -> Result<String, Value> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| policy_fault("TypeError", format!("{label} must be text")))
}

fn text_or_empty(value: &Value, label: &str) -> Result<String, Value> {
    if value.is_null() {
        Ok(String::new())
    } else {
        text(value, label)
    }
}

fn limit(message: &str) -> Value {
    task_error("TEAM_TASK_LIMIT", message)
}

fn task_error(code: &str, message: impl Into<String>) -> Value {
    json!({ "name": "AgentSdkError", "code": code, "message": message.into() })
}
