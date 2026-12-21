use super::{
    Deferred, Journal, Js, JsResult, Receipt, Scope, Stage, Type,
    capture::{CapturedBatch, Event},
    promise, settle_value,
};
use crate::observability::companion::advanced_journal::{RetainedEvent, acknowledgment};
use std::{cell::Cell, rc::Rc};

impl<J: Js> Journal<J> {
    pub(super) fn stage(self: &Rc<Self>, input: J::Value) -> JsResult<J> {
        self.check_closed()?;
        self.stage_captured(self.capture_event(input)?)
    }

    fn stage_captured(self: &Rc<Self>, event: Rc<Event>) -> JsResult<J> {
        self.check_failed()?;
        let id = event.id.clone();
        let json = event.payload.clone();
        let pending = self
            .pending
            .borrow()
            .get(&id)
            .map(|entry| (entry.json == json, entry.promise.clone()));
        if let Some((matches, pending)) = pending {
            return if matches {
                Ok(pending)
            } else {
                Err(self.failure("corrupt", "duplicate journal eventId has different data", None))
            };
        }

        let staged = self.enqueue(move |scope, state| state.write_event(scope, event.clone()))?;
        let token = Rc::new(());
        self.pending.borrow_mut().insert(
            id.clone(),
            Stage {
                token: Rc::clone(&token),
                json,
                promise: staged.clone(),
            },
        );
        let state = Rc::downgrade(self);
        let js = self.js;
        let failed = js.function(move |_| {
            if let Some(state) = state.upgrade() {
                state.drop_stage(&id, &token);
            }
            Ok(js.undefined())
        })?;
        js.call(&staged, "catch", &[failed])?;
        Ok(staged)
    }

    pub(super) fn drop_stage(&self, id: &str, token: &Rc<()>) {
        let mut pending = self.pending.borrow_mut();
        if pending.get(id).is_some_and(|entry| Rc::ptr_eq(&entry.token, token)) {
            pending.remove(id);
        }
    }

    async fn write_event(self: Rc<Self>, scope: Scope<J>, event: Rc<Event>) -> JsResult<J> {
        let root = scope.wait_result(self.root()).await?;
        self.write_record(&scope, &root, &event).await
    }

    pub(super) async fn write_record(self: &Rc<Self>, scope: &Scope<J>, root: &J::Value, event: &Event) -> JsResult<J> {
        self.check_failed()?;
        let js = self.js;
        let id = event.id.clone();
        let hash = event.hash.clone();
        let retained = self.retained.borrow().classify(&id, &hash);
        match retained {
            RetainedEvent::Changed => {
                return Err(self.failure("corrupt", "duplicate journal eventId has different data", None));
            }
            RetainedEvent::Duplicate => {
                if self.uses_mode("audit") {
                    self.sync(scope).await?;
                }
                return Ok(js.undefined());
            }
            RetainedEvent::New => (),
        }
        let bytes = self.bytes(js.string(&event.line()))?;
        let length = self.number(&bytes, "length")?;
        if length > 65.0 * 1024.0 * 1024.0 {
            return Err(self.failure("io", "journal record exceeds the recovery bound", None));
        }
        let critical = event.critical;
        self.ensure_capacity(scope, root, (length, critical)).await?;
        self.rotate(scope, root, length).await?;
        self.append(scope, bytes, length).await?;
        self.retained.borrow_mut().record(id, hash);
        if let Some(current) = self.current.borrow_mut().as_mut() {
            current.bytes += length;
        }
        self.unsynced.set(self.unsynced.get() + 1);
        if critical {
            self.critical.set(self.critical.get() + 1);
        }
        if self.uses_mode("audit") {
            self.sync(scope).await?;
        } else if self.uses_mode("reliable") {
            self.schedule_sync()?;
        }
        Ok(js.undefined())
    }

    pub(super) async fn export(self: Rc<Self>, scope: Scope<J>, batch: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        self.check_closed()?;
        self.check_failed()?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            return Err(js.throw(self.abort_reason(&signal)?));
        }
        let captured = self.capture_batch(&batch)?;
        let key = self
            .batch_key(&captured.id)?
            .ok_or_else(|| js.error("TypeError", "Expected a string journal batch ID"))?;
        let existing = self.batches.borrow().get(&key).cloned();
        if let Some(receipt) = existing {
            if receipt.hash != captured.hash {
                return Err(self.failure("corrupt", "duplicate journal batchId has different events", None));
            }
            return scope.wait_result(self.wait(&receipt.promise, signal)).await;
        }
        let ids = captured.ids.clone();
        let hash = captured.hash.clone();
        let state = Rc::clone(&self);
        let delivery = promise(js, |scope| state.deliver(scope, captured))?;
        let receipt = Rc::new(Receipt {
            ids,
            hash,
            promise: delivery.clone(),
            delivered: Cell::new(false),
        });
        self.batches.borrow_mut().insert(key.clone(), Rc::clone(&receipt));
        let state = Rc::downgrade(&self);
        let weak = Rc::downgrade(&receipt);
        let success = js.function(move |_| {
            if let Some(receipt) = weak.upgrade() {
                receipt.delivered.set(true);
            }
            Ok(js.undefined())
        })?;
        let weak = Rc::downgrade(&receipt);
        let failure = js.function(move |_| {
            if let Some((state, receipt)) = state.upgrade().zip(weak.upgrade()) {
                state.drop_receipt(&key, &receipt);
            }
            Ok(js.undefined())
        })?;
        js.call(&delivery, "then", &[success, failure])?;
        scope.wait_result(self.wait(&delivery, signal)).await
    }

    async fn deliver(self: Rc<Self>, scope: Scope<J>, batch: CapturedBatch<J>) -> JsResult<J> {
        let js = self.js;
        let CapturedBatch { id, events, ids, .. } = batch;
        if self.can_group(&events) {
            scope.wait_result(self.stage_group(events)).await?;
        } else {
            let staged = events
                .into_iter()
                .map(|event| self.stage_captured(event))
                .collect::<JsResult<J, Vec<_>>>()?;
            scope
                .wait_result(js.call(&js.global_value("Promise")?, "all", &[js.array(&staged)?]))
                .await?;
        }
        if !self.uses_mode("operational") {
            scope
                .wait_result(self.enqueue(|scope, state| state.sync_task(scope)))
                .await?;
        }
        for id in ids {
            self.pending.borrow_mut().remove(&id);
        }
        let result = acknowledgment(serde_json::Value::Null);
        let result = js.parse(js.string(&result.to_string()))?;
        js.set(&result, "batchId", &id)?;
        self.freeze(result)
    }

    fn batch_key(&self, id: &J::Value) -> JsResult<J, Option<String>> {
        let js = self.js;
        if js.type_of(id) == Type::String {
            Ok(js.text(&js.stringify(id.clone())?))
        } else {
            Ok(None)
        }
    }

    fn drop_receipt(&self, id: &str, receipt: &Rc<Receipt<J>>) {
        let mut batches = self.batches.borrow_mut();
        if batches.get(id).is_some_and(|current| Rc::ptr_eq(current, receipt)) {
            batches.remove(id);
        }
    }

    pub(super) async fn acknowledge_batch(self: Rc<Self>, scope: Scope<J>, id: J::Value) -> JsResult<J> {
        let js = self.js;
        let Some(id) = self.batch_key(&id)? else {
            return Ok(js.number(0.0));
        };
        let receipt = self.batches.borrow().get(&id).cloned();
        let Some(receipt) = receipt else {
            return Ok(js.number(0.0));
        };
        scope.wait_result(Ok(receipt.promise.clone())).await?;
        scope
            .wait_result(self.queue_acknowledgment(receipt.ids.clone()))
            .await?;
        self.drop_receipt(&id, &receipt);
        let count = u32::try_from(receipt.ids.len()).unwrap_or(u32::MAX);
        Ok(js.number(f64::from(count)))
    }

    pub(super) async fn acknowledge_events(self: Rc<Self>, scope: Scope<J>, ids: J::Value) -> JsResult<J> {
        let ids = self.capture_acknowledgments(ids)?;
        scope.wait_result(self.queue_acknowledgment(ids)).await
    }

    fn queue_acknowledgment(self: &Rc<Self>, ids: Vec<String>) -> JsResult<J> {
        self.enqueue(move |scope, state| state.apply_acknowledgment(scope, ids.clone()))
    }

    async fn apply_acknowledgment(self: Rc<Self>, scope: Scope<J>, ids: Vec<String>) -> JsResult<J> {
        let root = scope.wait_result(self.root()).await?;
        let previous = self.retained.borrow().cursor_ids();
        self.retained.borrow_mut().acknowledge(ids);
        if let Err(error) = self.persist_cursor(&scope, &root).await {
            self.retained.borrow_mut().restore_cursor(previous);
            return Err(error);
        }
        self.batches.borrow_mut().retain(|_, receipt| {
            !receipt.delivered.get()
                || !receipt
                    .ids
                    .iter()
                    .all(|id| self.retained.borrow().may_reclaim_receipt(id))
        });
        self.cleanup(&scope, &root, false).await?;
        Ok(self.js.undefined())
    }

    pub(super) fn event_ids(&self, values: &J::Value) -> JsResult<J, Vec<String>> {
        let js = self.js;
        js.elements(values)?
            .iter()
            .map(|value| {
                js.text(value)
                    .ok_or_else(|| js.error("TypeError", "Expected a string journal identifier"))
            })
            .collect()
    }

    fn abort_reason(&self, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let reason = js.get(signal, "reason")?;
        if js.nullish(&reason) {
            js.new_instance("Error", &[js.string("journal export aborted")])
        } else {
            Ok(reason)
        }
    }

    fn wait(self: &Rc<Self>, pending: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::new(js)?;
        let state = Rc::downgrade(self);
        let abort_signal = signal.clone();
        let abort_reject = reject.clone();
        let on_abort = js.function(move |_| {
            if let Some(state) = state.upgrade() {
                settle_value(js, &abort_reject, state.abort_reason(&abort_signal)?)?;
            }
            Ok(js.undefined())
        })?;
        js.listen(&signal, &on_abort)?;
        let handler = |callback| {
            let signal = signal.clone();
            let on_abort = on_abort.clone();
            js.function(move |[value, _, _]| {
                js.unlisten(&signal, &on_abort)?;
                settle_value(js, &callback, value)
            })
        };
        js.call(pending, "then", &[handler(resolve)?, handler(reject)?])?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            js.unlisten(&signal, &on_abort)?;
            js.invoke(&on_abort, &js.undefined(), &[])?;
        }
        Ok(promise)
    }
}
