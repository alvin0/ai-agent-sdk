use super::{Session, policy};
use crate::js_glue::{Js, JsResult, promise::promise};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

impl<J: Js> Session<J> {
    pub(super) fn compact(&self, invocation: J::Value, runtime: bool) -> JsResult<J> {
        let js = self.js;
        if runtime {
            self.admit("compact")?;
        }
        js.call_static(&self.get("lifecycle")?, "assertOpen", &[])?;
        if !runtime {
            self.admit("compact")?;
        }
        let ledger = self.prepare_compaction(&invocation, runtime)?;
        let result = Rc::new(RefCell::new(js.undefined()));
        let callbacks = self.compaction_callbacks(invocation, ledger, Rc::clone(&result))?;
        let input = js.record_static(&[("runtime", js.boolean(runtime))])?;
        let pending = self.task("sessionCompactPublic", input, callbacks)?;
        promise(js, |scope| async move {
            scope.wait_result(Ok(pending)).await?;
            Ok(result.borrow().clone())
        })
    }

    fn prepare_compaction(&self, invocation: &J::Value, runtime: bool) -> JsResult<J> {
        let js = self.js;
        let mut ledger = js.undefined();
        policy(
            js,
            "sessionPrepareCompact",
            &json!({ "runtime": runtime }),
            |step, _| {
                match step {
                    "ledger" => ledger = self.ledger()?,
                    "activate" => {
                        self.set("active", &js.boolean(true))?;
                        self.set("activeInvocation", invocation)?;
                    }
                    "hasHooks" => {
                        return Ok(Value::Bool(
                            !js.is_undefined(&js.get_static(&self.get("lifecycle")?, "registry")?),
                        ));
                    }
                    "scope" => {
                        let lifecycle = self.get("lifecycle")?;
                        let scope = js.call_static(
                            &lifecycle,
                            "createScope",
                            &[
                                self.signal(Some(invocation))?,
                                self.bind("observeLifecycle", &[])?,
                                ledger.clone(),
                            ],
                        )?;
                        js.set_static(&lifecycle, "scope", &scope)?;
                    }
                    "bindAccounting" => {
                        self.bind_compaction_accounting(&ledger)?;
                    }
                    _ => return Err(js.error("Error", "Unknown compaction setup effect")),
                }
                Ok(Value::Null)
            },
        )?;
        Ok(ledger)
    }

    fn bind_compaction_accounting(&self, ledger: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.maybe_bind("compactor", "bindCompactionAccounting", ledger.clone())?;
        if !js.is_undefined(&self.get("skillCatalog")?) {
            let logger = js.opt_get_static(&js.opt_get_static(ledger, "modelInvocation")?, "logger")?;
            self.maybe_bind("skillCatalog", "bindSkillProviderLogger", logger)?;
        }
        Ok(())
    }

    fn compaction_callbacks(
        &self,
        invocation: J::Value,
        ledger: J::Value,
        result: Rc<RefCell<J::Value>>,
    ) -> JsResult<J> {
        let js = self.js;
        let session = self.clone();
        let input = invocation.clone();
        let prepare = js.function(move |_| session.prepare_skills(js.get_static(&input, "signal")?, js.undefined()))?;
        let session = self.clone();
        let input = invocation.clone();
        let saved = Rc::clone(&result);
        let compact = js.function(move |_| {
            let compactor = session.get("compactor")?;
            let pending = if js.nullish(&compactor) {
                Ok(js.undefined())
            } else {
                js.call_static(&compactor, "compactNow", &[js.get_static(&input, "signal")?])
            };
            let saved = Rc::clone(&saved);
            promise(js, |scope| async move {
                let value = scope.wait_result(pending).await?;
                saved.replace(null_when_absent(js, value));
                Ok(js.undefined())
            })
        })?;
        let session = self.clone();
        let runtime = js.function(move |_| session.runtime_compaction(&invocation, &ledger, Rc::clone(&result)))?;
        js.record_static(&[
            ("prepare", prepare),
            ("compact", compact),
            ("compactRuntime", runtime),
            ("release", self.bind("releaseRun", &[])?),
        ])
    }

    fn runtime_compaction(
        &self,
        invocation: &J::Value,
        ledger: &J::Value,
        result: Rc<RefCell<J::Value>>,
    ) -> JsResult<J> {
        let js = self.js;
        let session = self.clone();
        let input = invocation.clone();
        let accounting = ledger.clone();
        let prepare =
            js.function(move |_| session.prepare_skills(js.get_static(&input, "signal")?, accounting.clone()))?;
        let options = js.record_static(&[
            ("invocation", invocation.clone()),
            ("accounting", ledger.clone()),
            ("prepare", prepare),
        ])?;
        let compactor = self.get("compactor")?;
        if !js.is_undefined(&compactor) {
            js.extend(&options, &[("compactor", compactor.clone())])?;
        }
        let pending = self.hook("runRuntimeCompaction", &[options]);
        promise(js, |scope| async move {
            result.replace(scope.wait_result(pending).await?);
            Ok(js.undefined())
        })
    }
}

fn null_when_absent<J: Js>(js: J, value: J::Value) -> J::Value {
    if js.nullish(&value) { js.null() } else { value }
}
