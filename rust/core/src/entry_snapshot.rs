//! Flat input graph shared by entry points. A node owns its length (for
//! arrays), optional host brand and fields. Empty tuples mark unread data
//! accessors, [null] records explicit undefined and [id] references another
//! node. Handles never enter Rust.
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Deserialize)]
pub(crate) struct Node(Option<u32>, Option<u32>, HashMap<String, Value>);

impl Node {
    pub fn length(&self) -> Option<u32> {
        self.0
    }
    pub fn brand(&self) -> Option<u32> {
        self.1
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.2
            .get(key)
            .filter(|v| !matches!(v.as_array().map(Vec::as_slice), Some([Value::Null])))
    }
    /// Closed records reject unknown keys even when explicitly undefined.
    pub fn own_keys(&self) -> impl Iterator<Item = &str> {
        self.2.keys().map(String::as_str)
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.own_keys().filter(|key| self.get(key).is_some())
    }
    pub fn items(&self) -> impl Iterator<Item = Option<&Value>> {
        // Stop at the first guaranteed hole. A sparse array's reported
        // length must never amplify work beyond the captured field count.
        let bound = u32::try_from(self.2.len().saturating_add(1)).unwrap_or(u32::MAX);
        (0..self.0.unwrap_or_default().min(bound)).map(|i| self.2.get(&i.to_string()))
    }
}

#[derive(Deserialize)]
pub(crate) struct Snapshot<T> {
    pub purpose: T,
    nodes: Vec<Node>,
}
impl<T> Snapshot<T> {
    pub fn root(&self) -> Option<&Node> {
        self.nodes.first()
    }
    pub fn resolve(&self, value: Option<&Value>) -> Option<&Node> {
        let [index] = value?.as_array()?.as_slice() else {
            return None;
        };
        self.nodes.get(usize::try_from(index.as_u64()?).ok()?)
    }
}
