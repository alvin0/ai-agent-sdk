mod write;

use super::{
    Js, JsResult, Type,
    promise::{Scope, promise},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

struct Stage<J: Js> {
    token: Rc<()>,
    payload: J::Value,
    promise: J::Value,
}

struct Exporter<J: Js> {
    js: J,
    hooks: J::Value,
    max_events: J::Value,
    max_bytes: J::Value,
    database: RefCell<Option<J::Value>>,
    database_promise: RefCell<Option<J::Value>>,
    pending: RefCell<HashMap<String, Stage<J>>>,
    closing: Cell<bool>,
}

pub(super) fn open<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get(&args, "0")?;
    let runtime = js.get(&args, "2")?;
    if !js.nullish(&runtime) {
        for name in ["policy", "borrow"] {
            js.set(&hooks, name, &js.get(&runtime, name)?)?;
        }
    }
    let field = |name: &str, fallback: J::Value| -> JsResult<J> {
        let value = js.get(&options, name)?;
        Ok(if js.nullish(&value) { fallback } else { value })
    };
    let id = field("id", js.string("indexeddb"))?;
    js.call(&hooks, "policy", &[js.string("browser.id"), id.clone()])?;
    let positive = |name, default| js.call(&hooks, "positiveSafeInteger", &[field(name, default)?, js.string(name)]);
    let max_events = positive("maxEvents", js.get(&hooks, "DEFAULT_MAX_EVENTS")?)?;
    let max_bytes = positive("maxBytes", js.get(&hooks, "DEFAULT_MAX_BYTES")?)?;
    let factory = js.call(&hooks, "requiredFactory", std::slice::from_ref(&options))?;
    let name = field("databaseName", js.get(&hooks, "DEFAULT_DATABASE_NAME")?)?;
    let name = js.call(&hooks, "safeDatabaseName", &[name])?;
    let timeout = positive("openTimeoutMs", js.get(&hooks, "DEFAULT_OPEN_TIMEOUT_MS")?)?;
    let bound = js.array(&[js.string("local-durable")])?;
    let bound = js.call(&js.global_value("Object")?, "freeze", &[bound])?;
    let owner = js.get(&args, "1")?;
    if !js.nullish(&owner) {
        js.set(&owner, "id", &id)?;
        js.set(&owner, "supportedBoundaries", &bound)?;
    }
    let api = js.record(&[("id", id), ("supportedBoundaries", bound)])?;
    let state = Rc::new(Exporter {
        js,
        hooks,
        max_events,
        max_bytes,
        database: RefCell::default(),
        database_promise: RefCell::default(),
        pending: RefCell::default(),
        closing: Cell::default(),
    });
    state.begin_open(factory, name, timeout)?;
    state.install(&api)?;
    Ok(api)
}

impl<J: Js> Exporter<J> {
    fn begin_open(self: &Rc<Self>, factory: J::Value, name: J::Value, timeout: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let open = js.function(move |_| {
            js.call(
                &hooks,
                "openDatabase",
                &[factory.clone(), name.clone(), timeout.clone()],
            )
        })?;
        let opening = self.hook("borrow", &[js.string("openDatabase"), open])?;
        let state = Rc::clone(self);
        let success = js.function(move |[database, _, _]| {
            if state.closing.get() {
                js.call(&database, "close", &[])?;
                return Err(state.closed_error());
            }
            state.database.replace(Some(database.clone()));
            Ok(database)
        })?;
        let opening = js.call(&opening, "then", &[success])?;
        js.call(&opening, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        self.database_promise.replace(Some(opening));
        Ok(())
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn database(&self) -> JsResult<J> {
        let value = self.database_promise.borrow().clone();
        value.ok_or_else(|| self.js.error("Error", "IndexedDB open was not started"))
    }

    fn closed_error(&self) -> J::Error {
        self.failure("browser observation exporter is closed")
    }

    fn failure(&self, message: &str) -> J::Error {
        let js = self.js;
        match (|| {
            js.construct(
                &js.get(&self.hooks, "BrowserObservationError")?,
                &[js.string("OBSERVABILITY_EXPORT_FAILED"), js.string(message)],
            )
        })() {
            Ok(error) => js.throw(error),
            Err(error) => error,
        }
    }

    fn install(self: &Rc<Self>, api: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        for method in ["export", "exportItems"] {
            let state = Rc::clone(self);
            let run = js.function(move |[input, signal, _]| {
                promise(js, |scope| Rc::clone(&state).deliver(scope, (method, input), signal))
            })?;
            js.set(api, method, &run)?;
        }
        for method in [
            "ready",
            "stageItem",
            "recoverEvents",
            "acknowledgeBatch",
            "stats",
            "pendingBatchIds",
            "shutdown",
        ] {
            let state = Rc::clone(self);
            let run = js.function(move |[input, _, _]| state.call(method, input))?;
            js.set(api, method, &run)?;
        }
        Ok(())
    }

    fn call(self: &Rc<Self>, method: &'static str, input: J::Value) -> JsResult<J> {
        if method == "stageItem" {
            return self.stage_item(input);
        }
        promise(self.js, |scope| Rc::clone(self).dispatch(scope, method, input))
    }

    async fn dispatch(self: Rc<Self>, scope: Scope<J>, method: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        match method {
            "ready" => {
                scope.wait_result(self.database()).await?;
                Ok(js.undefined())
            }
            "recoverEvents" => self.read_ordered(&scope, "events").await,
            "pendingBatchIds" => self.read_ordered(&scope, "batches").await,
            "acknowledgeBatch" => self.acknowledge(&scope, input).await,
            "stats" => self.stats(&scope).await,
            "shutdown" => self.shutdown(&scope).await,
            _ => Err(js.error("TypeError", "Unknown IndexedDB exporter method")),
        }
    }

    fn stage_item(self: &Rc<Self>, item: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.closing.get() {
            return Err(self.closed_error());
        }
        let identity = self.hook("itemIdentity", std::slice::from_ref(&item))?;
        let id = js.text(&js.stringify(js.get(&identity, "id")?)?).unwrap_or_default();
        let payload = js.call(&js.global_value("JSON")?, "stringify", &[item])?;
        let previous = self
            .pending
            .borrow()
            .get(&id)
            .map(|stage| (stage.payload.clone(), stage.promise.clone()));
        if let Some((previous, promise)) = previous {
            return if js.equal(&previous, &payload) {
                Ok(promise)
            } else {
                Err(self.failure("duplicate browser observation identity has different data"))
            };
        }
        let database = self.database.borrow().clone();
        let pending = if let Some(database) = database {
            self.write_item(database, identity, payload.clone())?
        } else {
            let state = Rc::clone(self);
            let payload = payload.clone();
            let write =
                js.function(move |[database, _, _]| state.write_item(database, identity.clone(), payload.clone()))?;
            js.call(&self.database()?, "then", &[write])?
        };
        let token = Rc::new(());
        self.pending.borrow_mut().insert(
            id.clone(),
            Stage {
                token: Rc::clone(&token),
                payload,
                promise: pending.clone(),
            },
        );
        let state = Rc::downgrade(self);
        let done = js.function(move |_| {
            if let Some(state) = state.upgrade() {
                state.clear_stage(&id, &token);
            }
            Ok(js.undefined())
        })?;
        js.call(&pending, "then", &[done.clone(), done])?;
        Ok(pending)
    }

    fn clear_stage(&self, id: &str, token: &Rc<()>) {
        let mut pending = self.pending.borrow_mut();
        if pending.get(id).is_some_and(|stage| Rc::ptr_eq(&stage.token, token)) {
            pending.remove(id);
        }
    }

    async fn deliver(
        self: Rc<Self>,
        scope: Scope<J>,
        (method, args): (&str, J::Value),
        signal: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let owner = js.get(&args, "0")?;
        let input = js.get(&args, "1")?;
        if method == "export" {
            let id = js.get(&input, "batchId")?;
            let created = js.get(&input, "createdAt")?;
            let items = js.get(&input, "events")?;
            let called = js.call(&owner, "exportItems", &[id, created, items, signal]);
            scope.wait_result(called).await?;
            return self.hook(
                "deepFreeze",
                &[js.record(&[
                    ("batchId", js.get(&input, "batchId")?),
                    ("accepted", js.boolean(true)),
                    ("retryable", js.boolean(false)),
                ])?],
            );
        }
        let id = js.get(&input, "0")?;
        let created = js.get(&input, "1")?;
        let items = js.get(&input, "2")?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            let reason = js.get(&signal, "reason")?;
            let reason = if js.nullish(&reason) {
                js.new_instance(
                    "DOMException",
                    &[js.string("browser observation export aborted"), js.string("AbortError")],
                )?
            } else {
                reason
            };
            return Err(js.throw(reason));
        }
        let stage = js.function(move |[item, _, _]| js.call(&owner, "stageItem", &[item]))?;
        let staged = js.call(&items, "map", &[stage])?;
        let all = js.call(&js.global_value("Promise")?, "all", &[staged])?;
        let all = js.call(&all, "then", &[js.function(move |_| Ok(js.undefined()))?])?;
        scope
            .wait_result(self.hook("raceAbort", &[all, signal.clone()]))
            .await?;
        let database = scope
            .wait_result(self.hook("raceAbort", &[self.database()?, signal.clone()]))
            .await?;
        let assigning = self.assign(database, (id, created), items)?;
        scope.wait_result(self.hook("raceAbort", &[assigning, signal])).await?;
        Ok(js.undefined())
    }

    async fn acknowledge(&self, scope: &Scope<J>, id: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.type_of(&id) != Type::String || js.equal(&id, &js.string("")) {
            return Err(js.error("TypeError", "batchId must be non-empty"));
        }
        let database = scope.wait_result(self.database()).await?;
        scope
            .wait_result(self.transaction(
                (database, &["events", "batches", "meta"]),
                ("browser.ack", id, "browser observation acknowledgment failed"),
                js.get(&self.hooks, "acknowledgmentEffects")?,
            ))
            .await
    }

    async fn read_ordered(&self, scope: &Scope<J>, store: &str) -> JsResult<J> {
        let js = self.js;
        let database = scope.wait_result(self.database()).await?;
        let txn = js.call(&database, "transaction", &[js.string(store), js.string("readonly")])?;
        let done = self.hook("transactionDone", std::slice::from_ref(&txn))?;
        let object = js.call(&txn, "objectStore", &[js.string(store)])?;
        let index = js.call(&object, "index", &[js.string("order")])?;
        let rows = self.hook("requestValue", &[js.call(&index, "getAll", &[])?]);
        let rows = scope.wait_result(rows).await?;
        scope.wait_result(Ok(done)).await?;
        let mut values = Vec::new();
        for row in js.elements(&rows)? {
            if store == "batches" {
                values.push(js.get(&row, "batchId")?);
            } else if js.truthy(&self.policy("browser.recoverable", js.get(&row, "itemKind")?)?) {
                values.push(js.parse(js.get(&row, "payloadJson")?)?);
            }
        }
        let values = js.array(&values)?;
        if store == "batches" {
            js.call(&js.global_value("Object")?, "freeze", &[values])
        } else {
            self.hook("deepFreeze", &[values])
        }
    }

    async fn stats(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let database = scope.wait_result(self.database()).await?;
        let stores = js.array(&[js.string("meta"), js.string("batches")])?;
        let txn = js.call(&database, "transaction", &[stores, js.string("readonly")])?;
        let done = self.hook("transactionDone", std::slice::from_ref(&txn))?;
        let meta = js.call(&txn, "objectStore", &[js.string("meta")])?;
        let request = js.call(&meta, "get", &[js.string("usage")])?;
        let usage = scope.wait_result(self.hook("requestValue", &[request])).await?;
        let usage = if js.nullish(&usage) {
            self.hook("defaultUsage", &[])?
        } else {
            usage
        };
        let batches = js.call(&txn, "objectStore", &[js.string("batches")])?;
        let request = js.call(&batches, "count", &[])?;
        let count = scope.wait_result(self.hook("requestValue", &[request])).await?;
        scope.wait_result(Ok(done)).await?;
        self.hook(
            "deepFreeze",
            &[js.record(&[
                ("eventCount", js.get(&usage, "eventCount")?),
                ("totalBytes", js.get(&usage, "totalBytes")?),
                ("batchCount", count),
            ])?],
        )
    }

    async fn shutdown(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        if self.closing.replace(true) {
            return Ok(js.undefined());
        }
        let promises = self
            .pending
            .borrow()
            .values()
            .map(|value| value.promise.clone())
            .collect::<Vec<_>>();
        let all = js.call(&js.global_value("Promise")?, "allSettled", &[js.array(&promises)?]);
        scope.wait_result(all).await?;
        if let Ok(database) = scope.wait_result(self.database()).await {
            js.call(&database, "close", &[])?;
        }
        self.database.take();
        Ok(js.undefined())
    }

    fn policy(&self, name: &str, input: J::Value) -> JsResult<J> {
        self.hook("policy", &[self.js.string(name), input])
    }
}
