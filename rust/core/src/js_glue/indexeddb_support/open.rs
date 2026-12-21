use super::{Deferred, Js, JsResult, browser_error, clear_handlers, database_error, policy};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Opening<J: Js> {
    js: J,
    hooks: J::Value,
    request: J::Value,
    timer: RefCell<Option<J::Value>>,
    blocked: Cell<bool>,
    settled: Cell<bool>,
    resolve: J::Value,
    reject: J::Value,
}

pub(super) fn open<J: Js>(js: J, hooks: J::Value, [factory, name, timeout]: [J::Value; 3]) -> JsResult<J> {
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let start = begin(js, hooks, [factory, name, timeout], (resolve, reject.clone()));
    if let Err(error) = start {
        js.invoke(&reject, &js.undefined(), &[js.caught(error)?])?;
    }
    Ok(promise)
}

fn begin<J: Js>(
    js: J,
    hooks: J::Value,
    [factory, name, timeout]: [J::Value; 3],
    (resolve, reject): (J::Value, J::Value),
) -> JsResult<J, ()> {
    let version = policy(js, "browser.schemaVersion", Value::Null)?;
    let request = js.call(&factory, "open", &[name, version])?;
    let state = Rc::new(Opening {
        js,
        hooks,
        request,
        timer: RefCell::default(),
        blocked: Cell::default(),
        settled: Cell::default(),
        resolve,
        reject,
    });
    let timeout_state = Rc::clone(&state);
    let callback =
        js.function(move |_| timeout_state.fail(timeout_state.error("browser observation database open timed out")?))?;
    let timer = js.global_call("setTimeout", &[callback, timeout])?;
    state.timer.replace(Some(timer));
    state.install()
}

impl<J: Js> Opening<J> {
    fn install(self: &Rc<Self>) -> JsResult<J, ()> {
        let js = self.js;
        for property in ["onblocked", "onerror", "onupgradeneeded", "onsuccess"] {
            let state = Rc::clone(self);
            let callback = js.function(move |[event, _, _]| state.handle(property, event))?;
            js.set(&self.request, property, &callback)?;
        }
        Ok(())
    }

    fn handle(&self, property: &str, event: J::Value) -> JsResult<J> {
        let js = self.js;
        match property {
            "onblocked" => {
                self.blocked.set(true);
                self.fail(self.error("browser observation database upgrade is blocked")?)
            }
            "onerror" => self.fail(js.get(&self.request, "error")?),
            "onupgradeneeded" => {
                let result = upgrade(js, &self.request, &event);
                if let Err(error) = result {
                    self.fail(js.caught(error)?)?;
                }
                Ok(js.undefined())
            }
            _ => self.succeed(),
        }
    }

    fn error(&self, message: &str) -> JsResult<J> {
        let js = self.js;
        browser_error(js, &self.hooks, "OBSERVABILITY_EXPORT_FAILED", js.string(message))
    }

    fn fail(&self, error: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.settled.replace(true) {
            return Ok(js.undefined());
        }
        self.cancel_timer()?;
        // The request may acquire the database after its deadline. Its remaining
        // listeners read the platform event target, so they cannot root the request.
        self.release_late_request()?;
        let message = if self.blocked.get() {
            "browser observation database upgrade is blocked"
        } else {
            "browser observation database is unavailable"
        };
        let error = database_error(js, &self.hooks, error, js.string(message))?;
        js.invoke(&self.reject, &js.undefined(), &[error])
    }

    fn cancel_timer(&self) -> JsResult<J, ()> {
        if let Some(timer) = self.timer.take() {
            self.js.clear_timer(timer)?;
        }
        Ok(())
    }

    fn release_late_request(&self) -> JsResult<J, ()> {
        let js = self.js;
        clear_handlers(js, &self.request, &["onblocked", "onerror"])?;
        let close = js.function(move |[event, _, _]| {
            let target = js.get(&event, "target")?;
            let db = js.get(&target, "result")?;
            js.call(&db, "close", &[])
        })?;
        js.set(&self.request, "onsuccess", &close)?;
        let late_upgrade = js.function(move |[event, _, _]| {
            let target = js.get(&event, "target")?;
            let _ = upgrade(js, &target, &event);
            Ok(js.undefined())
        })?;
        js.set(&self.request, "onupgradeneeded", &late_upgrade)?;
        Ok(())
    }

    fn succeed(&self) -> JsResult<J> {
        let js = self.js;
        let database = js.get(&self.request, "result")?;
        if self.settled.get() {
            return js.call(&database, "close", &[]);
        }
        if !has_schema(js, &database)? {
            js.call(&database, "close", &[])?;
            return self.fail(self.error("browser observation database schema is invalid")?);
        }
        self.settled.set(true);
        self.cancel_timer()?;
        clear_handlers(
            js,
            &self.request,
            &["onblocked", "onerror", "onupgradeneeded", "onsuccess"],
        )?;
        let close = js.function(move |[event, _, _]| {
            let database = js.get(&event, "target")?;
            js.call(&database, "close", &[])
        })?;
        js.set(&database, "onversionchange", &close)?;
        js.invoke(&self.resolve, &js.undefined(), &[database])
    }
}

fn has_schema<J: Js>(js: J, database: &J::Value) -> JsResult<J, bool> {
    let schema = policy(js, "browser.schema", Value::Null)?;
    for definition in js.elements(&schema)? {
        let stores = js.get(database, "objectStoreNames")?;
        if !js.truthy(&js.call(&stores, "contains", &[js.get(&definition, "name")?])?) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn upgrade<J: Js>(js: J, request: &J::Value, event: &J::Value) -> JsResult<J, ()> {
    let result = (|| {
        if js.equal(&js.get(event, "oldVersion")?, &js.number(0.0)) {
            create_schema(js, &js.get(request, "result")?)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = js
            .get(request, "transaction")
            .and_then(|txn| js.opt_call(&txn, "abort", &[]));
    }
    result
}

fn create_schema<J: Js>(js: J, database: &J::Value) -> JsResult<J, ()> {
    let schema = policy(js, "browser.schema", Value::Null)?;
    for definition in js.elements(&schema)? {
        let store = js.call(
            database,
            "createObjectStore",
            &[js.get(&definition, "name")?, js.get(&definition, "options")?],
        )?;
        for index in js.elements(&js.get(&definition, "indexes")?)? {
            js.call(&store, "createIndex", &js.elements(&index)?)?;
        }
    }
    Ok(())
}
