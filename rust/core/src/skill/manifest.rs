use std::{cmp::Ordering, collections::HashMap};

use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

/// Choose a row without copying resource bodies or live application objects.
#[derive(Clone, Copy)]
pub(super) enum Origin {
    Declared(usize),
    Embedded(usize),
}

#[derive(Default)]
pub(super) struct Manifest {
    paths: HashMap<String, usize>,
    rows: Vec<Origin>,
}

impl Manifest {
    pub(super) fn declare(&mut self, path: &str) -> bool {
        let row = self.rows.len();
        if self.paths.insert(path.to_owned(), row).is_some() {
            return false;
        }
        self.rows.push(Origin::Declared(row));
        true
    }

    pub(super) fn duplicate(id: &str, path: &str) -> String {
        format!("skill '{id}' has duplicate resource '{path}'")
    }

    pub(super) fn embed(&mut self, index: usize, path: &str) {
        let row = Origin::Embedded(index);
        if let Some(position) = self.paths.get(path).and_then(|position| self.rows.get_mut(*position)) {
            *position = row;
        } else {
            self.rows.push(row);
        }
    }

    pub(super) fn rows(self) -> Vec<Origin> {
        self.rows
    }
}

/// Dictionary order for native resource paths and filesystem discovery.
/// The JS host supplies its locale's own comparator.
pub fn compare_labels(left: &str, right: &str) -> Ordering {
    left.to_lowercase()
        .cmp(&right.to_lowercase())
        .then_with(|| right.cmp(left))
}

pub(super) fn plan(host: &mut PolicyEffect<'_>, input: &Value) -> PolicyResult {
    let mut plan = Manifest::default();
    while let Some(path) = host("nextDeclared", json!(!plan.rows.is_empty()))?.as_str() {
        if !plan.declare(path) {
            let id = host("skillId", Value::Null)?;
            let message = Manifest::duplicate(id.as_str().unwrap_or_default(), path);
            return Err(policy_fault("TypeError", message));
        }
    }
    let resources = input
        .as_array()
        .ok_or_else(|| policy_fault("TypeError", "Invalid resource keys"))?;
    for (index, path) in resources.iter().enumerate() {
        let path = path
            .as_str()
            .ok_or_else(|| policy_fault("TypeError", "Invalid resource key"))?;
        plan.embed(index, path);
    }
    let rows: Vec<_> = plan
        .rows()
        .into_iter()
        .map(|origin| match origin {
            Origin::Declared(row) => json!([false, row]),
            Origin::Embedded(row) => json!([true, row]),
        })
        .collect();
    let order = host("sort", json!(rows))?;
    let order = order
        .as_array()
        .ok_or_else(|| policy_fault("TypeError", "Invalid resource order"))?;
    let sorted = order
        .iter()
        .map(|index| {
            index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| rows.get(index))
                .cloned()
                .ok_or_else(|| policy_fault("TypeError", "Invalid resource index"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!(sorted))
}
