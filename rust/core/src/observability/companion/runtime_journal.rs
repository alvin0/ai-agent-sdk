mod disk;
pub mod export;
mod receipts;

use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{BridgeTask, SyncEffects, callback_error},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

#[derive(Clone)]
pub struct Journal(Rc<RefCell<State>>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    root_dir: String,
    mode: String,
    max_segment_bytes: u64,
    max_retained_bytes: u64,
    acknowledged_retention_ms: f64,
    sync_interval_ms: u64,
    sync_record_count: u64,
}

struct State {
    options: Options,
    root: Option<Value>,
    current: Option<disk::Segment>,
    unsynced: u64,
    unsynced_critical: u64,
    scheduled: bool,
    closing: bool,
    failed: bool,
    payloads: HashMap<String, String>,
    accepted: HashSet<String>,
    receipts: receipts::Receipts,
}

impl Journal {
    pub fn new(options: &str) -> serde_json::Result<Self> {
        let options = serde_json::from_str(&crate::js_json_utf16::encode(options))?;
        Ok(Self(Rc::new(RefCell::new(State {
            options,
            root: None,
            current: None,
            unsynced: 0,
            unsynced_critical: 0,
            scheduled: false,
            closing: false,
            failed: false,
            payloads: HashMap::new(),
            accepted: HashSet::new(),
            receipts: receipts::Receipts::default(),
        }))))
    }

    pub fn policy(&self, operation: &str, input: &str) -> serde_json::Result<String> {
        let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
        let reply = match self.decide(operation, &input) {
            Ok(value) => json!({"value": value}),
            Err(error) => json!({"error": callback_error(error)}),
        };
        Ok(crate::js_json_utf16::decode_with(reply.to_string(), true))
    }

    fn decide(&self, operation: &str, input: &Value) -> Result<Value, HostError> {
        let mut state = self.0.borrow_mut();
        match operation {
            "available" => {
                state.root()?;
                if state.closing {
                    return Err(io("runtime observation journal is closed"));
                }
                state.healthy()?;
                Ok(Value::Null)
            }
            "beginClose" => {
                state.closing = true;
                state.scheduled = false;
                Ok(Value::Null)
            }
            "failed" => {
                state.failed = true;
                Ok(Value::Null)
            }
            "isFailed" => Ok(json!(state.failed)),
            "timer" => {
                state.scheduled = false;
                Ok(Value::Null)
            }
            _ => receipts::decide(&mut state, operation, input),
        }
    }

    pub fn task(&self, operation: String, input: &str, effects: SyncEffects) -> serde_json::Result<BridgeTask> {
        let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
        let journal = self.clone();
        Ok(BridgeTask::new(effects, move |host, signal| async move {
            journal
                .run((&operation, &input), &host, &signal)
                .await
                .map_err(callback_error)
        })
        .with_js_utf16(true))
    }

    pub async fn run(
        &self,
        (operation, input): (&str, &Value),
        host: &impl Host,
        signal: &AbortSignal,
    ) -> Result<Value, HostError> {
        match operation {
            "ready" => self.ready(host, signal).await?,
            "stage" => self.stage(host, input, signal).await?,
            "sync" => self.sync(host, signal).await?,
            "wait" => host.sleep(input.as_u64().unwrap_or_default(), signal).await?,
            "commit" => self.commit(host, input, signal).await?,
            "close" => self.close(host, signal).await?,
            _ => return Err(HostError::Other("unknown runtime journal task".into())),
        }
        Ok(Value::Null)
    }

    async fn ready(&self, host: &impl Host, signal: &AbortSignal) -> Result<(), HostError> {
        check_abort(host, signal).await?;
        if self.0.borrow().root.is_some() {
            return Ok(());
        }
        let configured = json!(self.0.borrow().options.root_dir);
        let parent = host.call("runtimeJournal.root", configured, signal).await?;
        check_abort(host, signal).await?;
        let root = host.call("runtimeJournal.directory", parent, signal).await?;
        check_abort(host, signal).await?;
        let accepted = disk::load_cursor(host, &root, signal).await?;
        let recovered = host.call("runtimeJournal.read", root.clone(), signal).await?;
        self.0.borrow_mut().recover(accepted, &recovered)?;
        check_abort(host, signal).await?;
        self.open(host, &root, signal).await?;
        if let Err(error) = check_abort(host, signal).await {
            let _ = self.close_segment(host).await;
            return Err(error);
        }
        self.0.borrow_mut().root = Some(root);
        Ok(())
    }

    async fn stage(&self, host: &impl Host, item: &Value, signal: &AbortSignal) -> Result<(), HostError> {
        let result = self.write(host, item, signal).await;
        let mut state = self.0.borrow_mut();
        state.receipts.resolve_stage(text(item, "key"));
        if let Err(error) = &result
            && !matches!(error, HostError::Callback(value) if value.get("capacity") == Some(&Value::Bool(true)))
        {
            state.failed = true;
        }
        result
    }

    async fn write(&self, host: &impl Host, item: &Value, signal: &AbortSignal) -> Result<(), HostError> {
        self.0.borrow().healthy()?;
        let line = text(item, "line");
        let count = crate::js_json_utf16::text_size(line).1 as u64;
        if count > disk::SEGMENT_LIMIT {
            return Err(io("runtime journal record exceeds the recovery bound"));
        }
        self.observe_timer(host, signal).await?;
        self.rotate(host, count, signal).await?;
        self.require_capacity(host, (count, text(item, "priority")), signal)
            .await?;
        let target = {
            let state = self.0.borrow();
            let current = state
                .current
                .as_ref()
                .ok_or_else(|| io("runtime journal segment was not opened"))?;
            json!({"path": current.path, "line": line, "offset": current.bytes})
        };
        host.call("runtimeJournal.append", target, signal).await?;
        let (action, interval) = self.0.borrow_mut().record_write(item, count);
        match action {
            "sync" => self.sync(host, signal).await,
            "immediate" | "timer" => {
                let path = self.0.borrow().current.as_ref().map(|segment| segment.path.clone());
                host.call(
                    "runtimeJournal.schedule",
                    json!({"action": action, "interval": interval, "path": path}),
                    signal,
                )
                .await?;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    async fn observe_timer(&self, host: &impl Host, signal: &AbortSignal) -> Result<(), HostError> {
        let path = {
            let state = self.0.borrow();
            state
                .current
                .as_ref()
                .filter(|_| state.scheduled)
                .map(|segment| segment.path.clone())
        };
        if let Some(path) = path
            && host.call("runtimeJournal.takeTimer", path, signal).await? == true
        {
            let mut state = self.0.borrow_mut();
            state.scheduled = false;
            state.unsynced = 0;
            state.unsynced_critical = 0;
        }
        Ok(())
    }

    async fn commit(&self, host: &impl Host, keys: &Value, signal: &AbortSignal) -> Result<(), HostError> {
        let root = {
            let state = self.0.borrow();
            state.healthy()?;
            state.root()?
        };
        self.sync(host, signal).await?;
        let before = {
            let mut state = self.0.borrow_mut();
            let before = state.accepted.clone();
            state
                .accepted
                .extend(rows(keys).filter_map(Value::as_str).map(str::to_owned));
            before
        };
        let result = async {
            self.persist_cursor(host, &root, signal).await?;
            self.cleanup(host, &root, signal).await
        }
        .await;
        if result.is_err() {
            self.0.borrow_mut().accepted = before;
        }
        result
    }

    async fn close(&self, host: &impl Host, signal: &AbortSignal) -> Result<(), HostError> {
        let result = match check_abort(host, signal).await {
            Ok(()) => self.sync(host, signal).await,
            Err(error) => Err(error),
        };
        let close = self.close_segment(host).await;
        let mut state = self.0.borrow_mut();
        state.payloads.clear();
        state.receipts = receipts::Receipts::default();
        state.accepted.clear();
        close.and(result)
    }

    async fn sync(&self, host: &impl Host, signal: &AbortSignal) -> Result<(), HostError> {
        let path = {
            let state = self.0.borrow();
            let Some(segment) = state.current.as_ref().filter(|_| state.unsynced != 0) else {
                return Ok(());
            };
            segment.path.clone()
        };
        host.call("runtimeJournal.sync", path, signal).await?;
        let mut state = self.0.borrow_mut();
        state.unsynced = 0;
        state.unsynced_critical = 0;
        Ok(())
    }

    async fn close_segment(&self, host: &impl Host) -> Result<(), HostError> {
        let current = self.0.borrow_mut().current.take();
        if let Some(current) = current {
            host.call("runtimeJournal.close", current.path, &AbortSignal::default())
                .await?;
        }
        Ok(())
    }
}

impl State {
    fn root(&self) -> Result<Value, HostError> {
        self.root
            .clone()
            .ok_or_else(|| io("runtime observation journal is not ready"))
    }

    fn healthy(&self) -> Result<(), HostError> {
        if self.failed {
            return Err(fault("failed", "runtime observation journal has failed"));
        }
        Ok(())
    }

    fn recover(&mut self, accepted: HashSet<String>, input: &Value) -> Result<(), HostError> {
        self.accepted.extend(accepted);
        for record in rows(input) {
            let key = text(record, "key");
            let payload = text(record, "payloadJson");
            if self.payloads.get(key).is_some_and(|previous| previous != payload) {
                return Err(corrupt("duplicate runtime journal item has different data"));
            }
            self.payloads.insert(key.to_owned(), payload.to_owned());
        }
        self.accepted.retain(|key| self.payloads.contains_key(key));
        Ok(())
    }

    fn record_write(&mut self, item: &Value, bytes: u64) -> (&'static str, u64) {
        if let Some(current) = &mut self.current {
            current.bytes += bytes;
        }
        self.payloads
            .insert(text(item, "key").into(), text(item, "payloadJson").into());
        self.unsynced += 1;
        self.unsynced_critical += u64::from(text(item, "priority") == "critical");
        let action = match self.options.mode.as_str() {
            "audit" => "sync",
            "reliable" if self.unsynced_critical >= self.options.sync_record_count => {
                self.scheduled = false;
                "immediate"
            }
            "reliable" if !self.scheduled => {
                self.scheduled = true;
                "timer"
            }
            _ => "none",
        };
        (action, self.options.sync_interval_ms)
    }
}

async fn check_abort(host: &impl Host, signal: &AbortSignal) -> Result<(), HostError> {
    host.call("runtimeJournal.checkAbort", Value::Null, signal).await?;
    Ok(())
}

fn io(message: &str) -> HostError {
    fault("io", message)
}

fn corrupt(message: &str) -> HostError {
    fault("corrupt", message)
}

fn fault(kind: &str, message: &str) -> HostError {
    HostError::Callback(json!({"nodeFault": kind, "message": message}))
}

fn field<'a>(input: &'a Value, name: &str) -> &'a Value {
    input.get(name).unwrap_or(&Value::Null)
}

fn text<'a>(input: &'a Value, name: &str) -> &'a str {
    field(input, name).as_str().unwrap_or_default()
}

fn rows(input: &Value) -> impl Iterator<Item = &Value> {
    input.as_array().into_iter().flatten()
}
