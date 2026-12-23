use super::{History, Js, JsResult, free_index, freeze, number, validate};
use crate::js_glue::{
    callback::CallbackScope,
    history_validation::{self, candidate::Candidate},
    sync_policy::{encode, run_effects},
};

use serde_json::{Value, json};

struct Append<J: Js> {
    writes: J::Value,
    entries: J::Value,
    plan: J::Value,
    candidate: J::Value,
    validation: J::Value,
    pending: Option<J::Value>,
    failure: Option<J::Error>,
    batch: bool,
}

struct Chunk<J: Js> {
    writes: J::Value,
    events: J::Value,
    log: J::Value,
    capture: Candidate<J>,
    validation: J::Value,
    entries: J::Value,
    native_clone: bool,
}

impl<J: Js> History<J> {
    pub(super) fn append_batch(&self, writes: J::Value) -> JsResult<J> {
        let js = self.js;
        let limits = self.get("limits")?;
        let input = encode(
            js,
            js.record_static(&[
                ("count", js.get_static(&writes, "length")?),
                ("maxEntries", js.get_static(&limits, "maxEntries")?),
                ("maxBytes", js.get_static(&limits, "maxBytes")?),
            ])?,
        )?;
        let mut state = Append {
            writes,
            entries: js.array(&[])?,
            plan: js.undefined(),
            candidate: js.undefined(),
            validation: js.undefined(),
            pending: None,
            failure: None,
            batch: false,
        };
        let result = run_effects(
            js,
            |host| crate::history::transactions::dispatch("historyAppend", &input, host),
            |kind, payload| self.append_effect(&mut state, kind, payload),
        )
        .and_then(|_| freeze(js, state.entries));
        if !js.is_undefined(&state.validation) && !js.equal(&state.validation, &self.get("validation")?) {
            free_index(js, &state.validation)?;
        }
        result
    }

    fn append_effect(&self, state: &mut Append<J>, kind: &str, payload: Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "length" => return Ok(json!(self.journal.borrow().len())),
            "captureRetention" => state.plan = self.plan_batch(&state.writes)?,
            "baseBytes" => {
                let delta = js.get_static(&state.plan, "storedByteDelta")?;
                return Ok(json!(self.journal.borrow().stored_bytes() - number(js, &delta)));
            }
            "cloneOne" => {
                let seq = f64::from(self.journal.borrow().len()) + 1.0;
                let events = js.get_static(&state.plan, "events")?;
                let capture = Candidate::new(js, &self.get("limits")?, &self.api)?;
                let (entry, bytes) = self.capture_at((&state.writes, &events, &capture), "0", seq)?;
                state.candidate = entry;
                return Ok(json!(number(js, &bytes)));
            }
            "validateOne" => {
                self.validate_candidate(&state.candidate, &self.get("validation")?)?;
            }
            "validateDetached" => self.validate_detached(&state.candidate)?,
            "freezeOne" => self.admit_entry(&state.entries, state.candidate.clone())?,
            _ => return self.batch_or_publish(state, kind, payload),
        }
        Ok(Value::Null)
    }

    fn batch_or_publish(&self, state: &mut Append<J>, kind: &str, payload: Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "fork" => {
                state.validation = history_validation::state(js, &self.get("validation")?)?;
                let length = number(js, &js.get_static(&state.writes, "length")?);
                state.batch = length >= 512.0 && js.truthy(&self.api("usesNativeHistoryClone", &[])?);
            }
            "captureChunk" => return self.capture_chunk(state, &payload),
            "finishChunk" => {
                if let Some(entry) = state.pending.take() {
                    self.admit_entry(&state.entries, entry)?;
                }
            }
            "rethrow" => {
                return Err(state
                    .failure
                    .take()
                    .unwrap_or_else(|| js.error("Error", "Missing history failure")));
            }
            "writeRetained" => {
                self.commit_updates(&js.get_static(&state.plan, "updates")?)?;
            }
            "publishEntries" => {
                let bytes = payload
                    .as_f64()
                    .ok_or_else(|| js.error("Error", "Invalid history byte total"))?;
                self.commit(state.entries.clone(), js.number(bytes))?;
            }
            "publishIndex" => {
                self.replace_validation(state.validation.clone())?;
            }
            "publishRetention" => {
                self.commit_retention(&state.plan, &state.entries)?;
            }
            "rebuild" => {
                self.replace_validation(validate(js, &self.api, &self.get("log")?)?)?;
            }
            _ => return Err(js.error("Error", "Unexpected history transaction effect")),
        }
        Ok(Value::Null)
    }

    fn capture_at(
        &self,
        (writes, events, capture): (&J::Value, &J::Value, &Candidate<J>),
        index: &str,
        seq: f64,
    ) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let write = js.get(writes, index)?;
        let mut event = js.get(events, index)?;
        if js.nullish(&event) {
            event = js.get_static(&write, "event")?;
        }
        let surface = js.get_static(&write, "surfaceOp")?;
        let surface = if js.nullish(&surface) {
            js.string("append")
        } else {
            surface
        };
        capture.make([js.number(seq), event, surface])
    }

    fn validate_candidate(&self, row: &J::Value, validation: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let native = js.truthy(&self.api("usesNativeHistoryClone", &[])?);
        let reader = js.get_static(&self.api, "historyTextReader")?;
        history_validation::batch::admit_one(js, validation, row, (native, reader))
    }

    fn validate_detached(&self, row: &J::Value) -> JsResult<J, ()> {
        let detached = history_validation::state(self.js, &self.get("validation")?)?;
        let result = self.validate_candidate(row, &detached);
        free_index(self.js, &detached)?;
        result
    }

    fn admit_entry(&self, entries: &J::Value, entry: J::Value) -> JsResult<J, ()> {
        self.js
            .call_static(entries, "push", &[self.journals()?.freeze(entry)?])?;
        Ok(())
    }

    fn capture_chunk(&self, state: &mut Append<J>, payload: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let offset = |key: usize| {
            payload
                .get(key)
                .and_then(Value::as_f64)
                .ok_or_else(|| js.error("Error", "Invalid history window"))
        };
        let mut index = offset(0)?;
        let end = offset(1)?;
        let chunk = Chunk {
            writes: state.writes.clone(),
            events: js.get_static(&state.plan, "events")?,
            log: self.get("log")?,
            capture: Candidate::new(js, &self.get("limits")?, &self.api)?,
            validation: state.validation.clone(),
            entries: state.entries.clone(),
            native_clone: js.truthy(&self.api("usesNativeHistoryClone", &[])?),
        };
        let count = number(js, &js.get_static(&chunk.writes, "length")?);
        let full = end - index == count.min(512.0);
        let mut batch = history_validation::batch::Batch::new(
            js,
            &chunk.validation,
            (state.batch, js.get_static(&self.api, "historyTextReader")?),
        )?;
        let mut sizes = Vec::new();
        let mut partial = self.prefix(&chunk, (index, end), (batch.as_mut(), &mut sizes))?;
        index += sizes.len() as f64;
        let mut failed = false;
        while index < end {
            let defer = index + 1.0 == end && full;
            let result = self
                .capture_chunk_row(&chunk, (index, partial.take()), (&mut sizes, batch.as_mut()))
                .and_then(|entry| self.publish_chunk_row(state, &chunk.entries, (defer, entry)));
            if let Err(error) = result {
                state.failure = Some(error);
                failed = true;
                break;
            }
            index += 1.0;
        }
        if let Some(batch) = &mut batch {
            batch.flush()?;
        }
        Ok(json!({"sizes":sizes,"failed":failed}))
    }

    fn prefix(
        &self,
        chunk: &Chunk<J>,
        range: (f64, f64),
        (batch, sizes): (Option<&mut history_validation::batch::Batch<J>>, &mut Vec<f64>),
    ) -> JsResult<J, Option<J::Value>> {
        let Some(batch) = batch else { return Ok(None) };
        let js = self.js;
        if !chunk.native_clone || !self.journals()?.intrinsic_freeze()? {
            return Ok(None);
        }
        let base = number(js, &js.get_static(&chunk.log, "length")?);
        let append = js.array(&[
            chunk.writes.clone(),
            chunk.events.clone(),
            js.number(base),
            chunk.entries.clone(),
            js.get_static(&self.get("limits")?, "maxEntryBytes")?,
            js.get_static(&self.api, "historyJournalHooks")?,
        ])?;
        batch.window(range, (js.undefined(), append), sizes)
    }

    fn capture_chunk_row(
        &self,
        chunk: &Chunk<J>,
        (index, partial): (f64, Option<J::Value>),
        (sizes, batch): (&mut Vec<f64>, Option<&mut history_validation::batch::Batch<J>>),
    ) -> JsResult<J> {
        let js = self.js;
        let (entry, bytes) = if let Some(reply) = partial {
            chunk.capture.resume(&reply)?
        } else {
            let seq = number(js, &js.get_static(&chunk.log, "length")?) + index + 1.;
            self.capture_at((&chunk.writes, &chunk.events, &chunk.capture), &index.to_string(), seq)?
        };
        history_validation::admit(js, &entry, &chunk.validation, (batch, chunk.native_clone))?;
        sizes.push(number(js, &bytes));
        Ok(entry)
    }

    fn publish_chunk_row(
        &self,
        state: &mut Append<J>,
        entries: &J::Value,
        (defer, entry): (bool, J::Value),
    ) -> JsResult<J, ()> {
        if defer {
            state.pending = Some(entry);
            Ok(())
        } else {
            self.admit_entry(entries, entry)
        }
    }
}

pub(super) fn restore<J: Js>(js: J, api: &J::Value, args: &J::Value) -> JsResult<J> {
    let resolved = js.call_static(api, "resolveHistoryLimits", &[js.get_static(args, "3")?])?;
    let retention = js.call_static(api, "resolveImageRetention", &[js.get_static(args, "4")?])?;
    let state = js.record_static(&[
        ("resolved", resolved),
        ("retention", retention),
        ("snapshot", js.get_static(args, "2")?),
        ("create", js.get_static(args, "5")?),
    ])?;
    let hooks = api.clone();
    let transaction = state.clone();
    let mut lifetime = CallbackScope::new(js);
    let effect = lifetime.function(move |[kind, value, _]| {
        restore_effect(js, &hooks, &transaction, (&js.text(&kind).unwrap_or_default(), value))
    })?;
    js.call_static(
        api,
        "agentPolicy",
        &[js.string("historyLoadSnapshot"), js.null(), effect],
    )?;
    js.get_static(&state, "owner")
}

fn restore_effect<J: Js>(js: J, api: &J::Value, state: &J::Value, (kind, payload): (&str, J::Value)) -> JsResult<J> {
    let resolved = js.get_static(state, "resolved")?;
    let retention = js.get_static(state, "retention")?;
    let source = || js.get_static(state, "source");
    let clone = || js.get_static(state, "clone");
    let call = |name, args: &[J::Value]| js.call(api, name, args);
    let store = |key, value| -> JsResult<J> {
        js.set(state, key, &value)?;
        Ok(js.undefined())
    };
    match kind {
        "prepare" => {
            let rows = history_validation::snapshot(
                js,
                &js.get_static(state, "snapshot")?,
                &js.get_static(&resolved, "maxEntries")?,
            )?;
            store("source", rows)?;
            Ok(js.boolean(js.equal(&js.opt_get_static(&retention, "persist")?, &js.string("drop-pruned"))))
        }
        "preflight" => {
            let limits = if js.equal(&payload, &js.boolean(true)) {
                call("preRetentionLimits", &[resolved])?
            } else {
                resolved
            };
            history_validation::bytes(js, &source()?, &limits, &js.get_static(api, "readHistorySizes")?)
        }
        "clone" => store("clone", call("cloneHistoryValue", &[source()?])?),
        "prune" => store("pruned", call("pruneSnapshotImages", &[clone()?, retention])?),
        "measure" => {
            let measure = js.get_static(api, "readHistorySizes")?;
            store("bytes", history_validation::bytes(js, &clone()?, &resolved, &measure)?)
        }
        "validate" => store("validation", validate(js, api, &clone()?)?),
        "freeze" => {
            let entries = clone()?;
            let entries = if js.equal(&payload, &js.boolean(true)) {
                js.call_static(&entries, "map", &[js.get_static(api, "deepFreeze")?])?
            } else {
                super::Journals {
                    js,
                    hooks: js.get_static(api, "historyJournalHooks")?,
                }
                .freeze_rows(entries, js.get_static(api, "freezeDetachedHistory")?)?
            };
            store("entries", entries)
        }
        "hydrate" => {
            let host = js.invoke(&js.get_static(state, "create")?, &js.undefined(), &[resolved])?;
            store("owner", js.call_static(&host, "hydrate", std::slice::from_ref(state))?)
        }
        _ => Err(js.error("Error", "Unexpected history restore effect")),
    }
}
