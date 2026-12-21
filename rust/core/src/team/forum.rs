//! Team message board. Sessions supply the caller identity, never the arguments.
//! The event journal is authoritative. Replaying it never emits mail.
mod backend;
mod read;
#[cfg(test)]
mod tests;

use super::{managed_catalog::Tool, memory::Binding, validate_member_name};
use backend::{BoardBackend, Change, Local, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, &'static str>;
const ITEMS: usize = 1024;
const BYTES: usize = 4 * 1024 * 1024;
const OUTPUT: usize = 12 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    channels: Vec<Channel>,
    binding: Option<Binding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Channel {
    name: String,
    #[serde(default, deserialize_with = "acl")]
    read: Option<Vec<String>>,
    #[serde(default, deserialize_with = "acl")]
    post: Option<Vec<String>>,
    #[serde(default, deserialize_with = "acl")]
    reply: Option<Vec<String>>,
}

// Absence means all readers. Explicit null must never widen access.
fn acl<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Vec<String>>, D::Error> {
    Vec::<String>::deserialize(d).map(Some)
}

fn path(s: &str) -> bool {
    s == "/root"
        || s.strip_prefix("/root/")
            .is_some_and(|name| validate_member_name(name, "board member").is_ok())
}

fn allows(acl: &Option<Vec<String>>, who: &str) -> bool {
    acl.as_ref().is_none_or(|list| list.iter().any(|s| s == who))
}
impl Config {
    pub(crate) fn open(self, team: &str) -> Result<Box<Board>> {
        if self.channels.is_empty() || self.channels.len() > 32 {
            return Err("expected 1 to 32 channels");
        }
        let mut names = BTreeSet::new();
        for c in &self.channels {
            if c.name.len() > 64 || validate_member_name(&c.name, "channel").is_err() || !names.insert(&c.name) {
                return Err("invalid or duplicate board channel");
            }
            if [&c.read, &c.post, &c.reply]
                .into_iter()
                .flatten()
                .any(|acl| acl.len() > 128 || !acl.iter().all(|p| path(p)))
            {
                return Err("invalid board permission");
            }
        }
        let backend: Box<dyn BoardBackend> = match self.binding {
            None => Box::new(Local),
            Some(binding) => Box::new(Store::new(binding, team)?),
        };
        Ok(Box::new(Board {
            channels: self.channels,
            data: Data::default(),
            backend,
        }))
    }
}

pub(crate) struct Board {
    channels: Vec<Channel>,
    data: Data,
    backend: Box<dyn BoardBackend>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Write {
    channel: String,
    request_id: String,
    thread_id: Option<String>,
    text: String,
    #[serde(default)]
    mentions: Vec<String>,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Subscription {
    channel: String,
    request_id: String,
    thread_id: Option<String>,
    subscribed: bool,
}
#[derive(Deserialize, Serialize, PartialEq)]
enum Action {
    Post(Write),
    Append(Write),
    Subscribe(Subscription),
}

impl Action {
    fn input(&self) -> (&str, Option<&str>, &str) {
        match self {
            Self::Post(w) | Self::Append(w) => (&w.channel, w.thread_id.as_deref(), &w.request_id),
            Self::Subscribe(s) => (&s.channel, s.thread_id.as_deref(), &s.request_id),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    author: String,
    at: String,
    action: Action,
}

#[derive(Default)]
struct Data {
    entries: Vec<Entry>,
    // Post ids are one-based positions in this index, independent of subscriptions.
    posts: Vec<usize>,
    watches: BTreeMap<(String, Option<String>), BTreeMap<String, bool>>,
    requests: BTreeMap<(String, String), (usize, Value)>,
    bytes: usize,
}
pub(crate) struct Notice {
    pub(crate) author: String,
    pub(crate) recipients: BTreeSet<String>,
    pub(crate) text: String,
    pub(crate) at: String,
}
pub(crate) struct Reply {
    pub(crate) value: Value,
    pub(crate) notice: Option<Notice>,
}
impl Reply {
    fn plain(value: Value) -> Self {
        Self { value, notice: None }
    }
}

impl Board {
    pub(crate) fn durable(&self) -> bool {
        self.backend.durable()
    }
    pub(crate) fn load(&mut self) -> Result<Value> {
        self.backend.load()
    }
    pub(crate) fn receipt(&mut self, id: u32, result: Value) -> Result<Reply> {
        match self.backend.receipt(id, result)? {
            Change::Loaded(data) => {
                self.data = data;
                Ok(Reply::plain(Value::Null))
            }
            Change::Publish(entry, size) => Ok(self.publish(entry, size)),
            Change::Unchanged => Ok(Reply::plain(Value::Null)),
        }
    }
    fn channel(&self, who: &str, name: &str) -> Result<&Channel> {
        self.channels
            .iter()
            .find(|c| c.name == name && allows(&c.read, who))
            .ok_or("channel unavailable")
    }
    pub(crate) fn tool(&mut self, who: &str, (tool, raw): (Tool, &str), at: &str) -> Result<Reply> {
        self.backend.ready()?;
        if !path(who) {
            return Err("invalid board author");
        }
        let action = match tool {
            Tool::BoardPost => Action::Post(parse(raw)?),
            Tool::BoardAppend => Action::Append(parse(raw)?),
            Tool::BoardSubscribe => Action::Subscribe(parse(raw)?),
            _ => return self.read(who, tool, raw).map(Reply::plain),
        };
        let (channel, thread, key) = action.input();
        let c = self.channel(who, channel)?;
        if !matches!(action, Action::Subscribe(_)) && !allows(if thread.is_some() { &c.reply } else { &c.post }, who) {
            return Err("board write not permitted");
        }
        if let Some((index, receipt)) = self.data.requests.get(&(who.to_owned(), key.to_owned())) {
            return if self.data.entries.get(*index).is_some_and(|e| e.action == action) {
                Ok(Reply::plain(receipt.clone()))
            } else {
                Err("request_id reused for a different operation")
            };
        }
        let entry = Entry {
            author: who.into(),
            at: at.into(),
            action,
        };
        let size = self.data.validate(&entry)?;
        match self.backend.stage(&self.data, entry, size)? {
            backend::Stage::Local(entry) => Ok(self.publish(entry, size)),
            backend::Stage::Pending(request) => Ok(Reply::plain(request)),
        }
    }

    fn publish(&mut self, entry: Entry, size: usize) -> Reply {
        let notice = if let Action::Post(w) = &entry.action {
            let scope = (w.channel.clone(), w.thread_id.clone());
            let watchers = self.data.watches.get(&scope);
            let mut recipients: BTreeSet<_> = w.mentions.iter().cloned().collect();
            if let Some(watchers) = watchers {
                recipients.extend(watchers.keys().cloned());
                recipients.retain(|who| watchers.get(who) != Some(&false));
            }
            recipients.retain(|p| *p != entry.author && self.channel(p, &w.channel).is_ok());
            let id = self.data.posts.len() + 1;
            let preview: String = w.text.chars().take(240).collect();
            Some(Notice {
                author: entry.author.clone(),
                at: entry.at.clone(),
                recipients,
                text: format!(
                    "[Board {} · p{id} by {}] {preview}…\nUse read_post for the rest (post_id: p{id}).",
                    w.channel, entry.author
                ),
            })
        } else {
            None
        };
        Reply {
            notice,
            value: self.data.apply(entry, size),
        }
    }
}
fn parse<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T> {
    serde_json::from_str(raw).map_err(|_| "invalid message board arguments")
}
impl Data {
    fn post(&self, id: &str) -> Option<(&Entry, &Write)> {
        let index = id.strip_prefix('p')?.parse::<usize>().ok()?;
        if id != format!("p{index}") {
            return None;
        }
        let entry = self.entries.get(*self.posts.get(index.checked_sub(1)?)?)?;
        match &entry.action {
            Action::Post(w) | Action::Append(w) => Some((entry, w)),
            Action::Subscribe(_) => None,
        }
    }
    fn thread(&self, channel: &str, id: Option<&str>) -> Result<()> {
        if let Some(id) = id
            && !self
                .post(id)
                .is_some_and(|(_, w)| w.thread_id.is_none() && w.channel == channel)
        {
            return Err("unknown root post for this channel");
        }
        Ok(())
    }
    fn validate(&self, entry: &Entry) -> Result<usize> {
        let (channel, thread, id) = entry.action.input();
        if !path(&entry.author)
            || entry.at.is_empty()
            || entry.at.len() > 128
            || channel.len() > 64
            || validate_member_name(channel, "channel").is_err()
        {
            return Err("invalid board record");
        }
        self.thread(channel, thread)?;
        if id.is_empty()
            || id.len() > 128
            || id.trim() != id
            || id.chars().any(char::is_control)
            || self.requests.contains_key(&(entry.author.clone(), id.to_owned()))
        {
            return Err("invalid or duplicate request_id");
        }
        if let Action::Post(w) | Action::Append(w) = &entry.action {
            if w.text.trim().is_empty() || w.text.len() > 65536 {
                return Err("expected 1 to 65536 bytes of post text");
            }
            if w.mentions.len() > 8 || !w.mentions.iter().all(|p| path(p)) {
                return Err("expected up to 8 member paths");
            }
        }
        let size = serde_json::to_vec(entry).map_err(|_| "invalid board record")?.len();
        if self.entries.len() >= ITEMS || self.bytes + size > BYTES {
            return Err("board capacity reached");
        }
        Ok(size)
    }
    fn apply(&mut self, entry: Entry, size: usize) -> Value {
        let index = self.entries.len();
        let (channel, thread, key) = entry.action.input();
        let result = match &entry.action {
            Action::Subscribe(s) => {
                self.watches
                    .entry((channel.into(), s.thread_id.clone()))
                    .or_default()
                    .insert(entry.author.clone(), s.subscribed);
                json!({"channel":channel,"thread_id":thread,"subscribed":s.subscribed})
            }
            Action::Post(_) | Action::Append(_) => {
                self.posts.push(index);
                let id = format!("p{}", self.posts.len());
                let root = thread.unwrap_or(&id);
                if matches!(entry.action, Action::Post(_)) {
                    self.watches
                        .entry((channel.into(), Some(root.into())))
                        .or_default()
                        .entry(entry.author.clone())
                        .or_insert(true);
                }
                json!({"post_id":id,"thread_id":root,"channel":channel,"author":entry.author})
            }
        };
        self.bytes += size;
        self.requests
            .insert((entry.author.clone(), key.into()), (index, result.clone()));
        self.entries.push(entry);
        result
    }
}
