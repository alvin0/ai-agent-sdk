//! Decode one managed spawn batch before reserving any of its worker slots.
use super::super::managed_request::SpawnRequest;
use crate::provider_http::policy::js_trim;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Invalid {
    Arguments,
    UnknownField,
    Empty,
    Join,
    TooMany(u16),
    Item(String),
    DuplicateItemId,
}

impl Invalid {
    pub(super) fn message(&self) -> String {
        match self {
            Self::Arguments => "spawn_agents arguments must be an object".into(),
            Self::UnknownField => "unknown spawn_agents field".into(),
            Self::Empty => "spawn_agents tasks must be a non-empty array".into(),
            Self::Join => "join must be a boolean".into(),
            Self::TooMany(limit) => format!("spawn_agents accepts at most {limit} tasks"),
            Self::Item(message) => message.clone(),
            Self::DuplicateItemId => "duplicate batch item_id".into(),
        }
    }
}

pub(super) struct SpawnBatch {
    pub(super) tasks: Vec<Item>,
    pub(super) dispatch: Dispatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Dispatch {
    Push,
    Join,
}

pub(super) struct Item {
    pub(super) request: SpawnRequest,
    item_id: Option<String>,
}

impl SpawnBatch {
    pub(super) fn parse(value: Value, maximum: u16) -> Result<Self, Invalid> {
        let Value::Object(mut args) = value else {
            return Err(Invalid::Arguments);
        };
        if args.keys().any(|key| !matches!(key.as_str(), "tasks" | "join")) {
            return Err(Invalid::UnknownField);
        }
        let Some(Value::Array(rows)) = args.remove("tasks") else {
            return Err(Invalid::Empty);
        };
        if rows.is_empty() {
            return Err(Invalid::Empty);
        }
        if rows.len() > usize::from(maximum) {
            return Err(Invalid::TooMany(maximum));
        }
        let dispatch = match args.remove("join") {
            Some(Value::Bool(true)) => Dispatch::Join,
            None | Some(Value::Bool(false)) => Dispatch::Push,
            _ => return Err(Invalid::Join),
        };
        let tasks = rows.into_iter().map(Item::parse).collect::<Result<_, _>>()?;
        Ok(Self { tasks, dispatch })
    }
}

impl Item {
    fn parse(value: Value) -> Result<Self, Invalid> {
        let Value::Object(mut task) = value else {
            return Err(Invalid::Item("spawn_agents task must be an object".into()));
        };
        if task.keys().any(|key| {
            !matches!(
                key.as_str(),
                "name" | "item_id" | "task" | "context" | "fork" | "role" | "writes"
            )
        }) {
            return Err(Invalid::Item(
                "batch tasks are independent: unknown field (dependencies are not allowed)".into(),
            ));
        }
        let item_id = match task.remove("item_id") {
            None => None,
            Some(Value::String(id)) if crate::js_json_utf16::text_size(&id).1 > 128 => {
                return Err(Invalid::Item("item_id exceeds the 128-byte limit".into()));
            }
            Some(Value::String(id)) if !js_trim(&id).is_empty() => Some(id),
            _ => {
                return Err(Invalid::Item("item_id must be a non-empty string".into()));
            }
        };
        let request = SpawnRequest::model(Value::Object(task)).map_err(Invalid::Item)?;
        Ok(Self { request, item_id })
    }

    pub(super) fn into_request(self, default_name: &str) -> (SpawnRequest, String) {
        let id = self.item_id.unwrap_or_else(|| default_name.into());
        (self.request, id)
    }
}

pub(super) fn check_ids<'a>(ids: impl IntoIterator<Item = &'a str>) -> Result<(), Invalid> {
    let mut seen = BTreeSet::new();
    if ids.into_iter().any(|id| !seen.insert(id)) {
        return Err(Invalid::DuplicateItemId);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Dispatch, Invalid, SpawnBatch, check_ids};
    use crate::run_engine::wire::decode;

    fn read(raw: &str, maximum: u16) -> Result<SpawnBatch, Invalid> {
        let value = decode(raw).map_err(|error| Invalid::Item(format!("invalid arguments: {error}")))?;
        SpawnBatch::parse(value, maximum)
    }

    #[test]
    fn validates_the_batch_limit_and_coverage_ids_before_reserving_workers() -> Result<(), Invalid> {
        let raw = r#"{"tasks":[{"task":"look","item_id":"one"},{"task":"summarize"}],"join":true}"#;
        assert!(matches!(read(raw, 1), Err(Invalid::TooMany(1))));
        let batch = read(raw, 2)?;
        assert_eq!(batch.dispatch, Dispatch::Join);
        let ids = batch
            .tasks
            .into_iter()
            .map(|item| item.into_request("one").1)
            .collect::<Vec<_>>();
        assert_eq!(check_ids(ids.iter().map(String::as_str)), Err(Invalid::DuplicateItemId));
        Ok(())
    }
}
