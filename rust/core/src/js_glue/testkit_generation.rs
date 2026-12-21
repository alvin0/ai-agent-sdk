mod checks;
mod execute;

use super::{
    Js, JsResult, Type,
    callback::CallbackScope,
    promise::{Scope, promise},
};
use std::{cell::RefCell, rc::Rc, slice::from_ref};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let fixture = js.get(&args, "0")?;
    let options = js.get(&args, "1")?;
    promise(js, |scope| async move {
        let timeouts = js.invoke(&js.get(&hooks, "resolveTimeouts")?, &js.undefined(), from_ref(&options))?;
        let suite = Rc::new(Suite {
            js,
            fixture,
            timeouts,
            hooks,
            success: RefCell::default(),
            bounded: RefCell::default(),
        });
        suite.run(&scope, options).await
    })
}

struct Suite<J: Js> {
    js: J,
    fixture: J::Value,
    timeouts: J::Value,
    hooks: J::Value,
    success: RefCell<Option<J::Value>>,
    bounded: RefCell<Option<J::Value>>,
}

impl<J: Js> Suite<J> {
    async fn run(self: Rc<Self>, scope: &Scope<J>, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut callbacks = CallbackScope::new(js);
        let checks = Rc::clone(&self);
        let generation = callbacks.function(move |[name, _, _]| {
            let suite = Rc::clone(&checks);
            promise(js, |scope| async move { suite.check_evidence(&scope, &name).await })
        })?;
        let suite = Rc::clone(&self);
        let embedding = callbacks.function(move |_| suite.embedding_checks(&options))?;
        let entries = js.array(&[
            js.array(&[js.string("testkit.generationCheck"), generation])?,
            js.array(&[js.string("testkit.embeddingChecks"), embedding])?,
        ])?;
        let callbacks_map = js.new_instance("Map", &[entries])?;
        let report = scope
            .wait_result(self.invoke("task", &[js.string("testkit.generation"), js.null(), callbacks_map]))
            .await?;
        let checks = js.get(&report, "checks")?;
        for check in js.elements(&checks)? {
            self.freeze(check)?;
        }
        let report = self.freeze(js.record(&[
            ("schemaVersion", js.get(&report, "schemaVersion")?),
            ("status", js.get(&report, "status")?),
            ("checks", self.freeze(checks)?),
            ("passed", js.get(&report, "passed")?),
            ("failed", js.get(&report, "failed")?),
        ])?)?;
        if js
            .numeric(&js.get(&report, "failed")?)
            .is_some_and(|failed| failed > 0.0)
        {
            return Err(js.throw(js.construct(&js.get(&self.hooks, "ProviderConformanceError")?, &[report])?));
        }
        Ok(report)
    }

    async fn check_evidence(&self, scope: &Scope<J>, name: &J::Value) -> JsResult<J> {
        let name = self.js.text(name).unwrap_or_default();
        let value = super::testkit_report::check_failure(self.js, self.check(scope, &name).await)?;
        self.invoke("checkEvidence", &[value])
    }

    fn embedding_checks(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&js.get(options, "embedding")?) {
            return js.array(&[]);
        }
        self.invoke(
            "collectEmbeddingConformanceChecks",
            &[js.get(options, "embedding")?, self.timeouts.clone()],
        )
    }

    fn invoke(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, name)?, &js.undefined(), args)
    }

    fn assert(&self, condition: bool, message: &str) -> JsResult<J, ()> {
        let js = self.js;
        if condition {
            Ok(())
        } else {
            Err(js.throw(js.construct(
                &js.get(&self.hooks, "ConformanceAssertionError")?,
                &[js.string(message)],
            )?))
        }
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn snapshot(&self, candidate: &J::Value) -> JsResult<J> {
        self.js.call(&self.js.get(candidate, "control")?, "snapshot", &[])
    }

    fn snapshot_counts(&self, value: J::Value, (setup, cleanup): (f64, f64), dispatch: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let facts = js.array(&[
            js.get(&value, "setupCalls")?,
            js.get(&value, "cleanupCalls")?,
            js.get(&value, "dispatchCalls")?,
            js.number(setup),
            js.number(cleanup),
            dispatch,
        ])?;
        self.policy("snapshot", facts)
    }

    fn policy(&self, name: &str, input: J::Value) -> JsResult<J, ()> {
        self.invoke("assertPolicy", &[self.js.string(name), input]).map(|_| ())
    }

    fn create(&self, scenario: &str, id: &str, route: &str) -> JsResult<J> {
        let js = self.js;
        let request = js.record(&[
            ("scenario", js.string(scenario)),
            ("id", js.string(id)),
            ("route", js.string(route)),
            ("privateSentinel", self.config("failureSentinel")?),
        ])?;
        let fixture = self.fixture.clone();
        let (call, _owner) = js.scoped_function(move |_| js.call(&fixture, "create", from_ref(&request)))?;
        let case = self.invoke("callFixture", &[call])?;
        self.assert(
            !js.nullish(&case) && js.type_of(&case) == Type::Object,
            "fixture did not return a case",
        )?;
        self.assert(
            js.equal(&js.get(&case, "route")?, &js.string(route))
                && js.equal(&js.get(&js.get(&case, "plugin")?, "id")?, &js.string(id)),
            "fixture changed requested identity",
        )?;
        let routes = || js.get(&js.get(&case, "plugin")?, "routes");
        self.assert(
            js.numeric(&js.get(&routes()?, "length")?) == Some(1.0)
                && js.equal(&js.get(&routes()?, "0")?, &js.string(route)),
            "fixture changed requested route",
        )?;
        Ok(case)
    }

    fn config(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.js.get(&self.hooks, "config")?, key)
    }

    fn agent(&self, candidate: &J::Value, runtime: &J::Value) -> JsResult<J> {
        let js = self.js;
        let id = js.call(
            &js.string("agent-"),
            "concat",
            &[js.get(&js.get(candidate, "plugin")?, "id")?],
        )?;
        let model = js.record(&[
            ("provider", js.get(candidate, "route")?),
            ("id", js.get(candidate, "model")?),
        ])?;
        let definition = js.record(&[
            ("id", id),
            ("instructions", js.string("Run provider conformance.")),
            ("model", model),
            ("compaction", js.boolean(false)),
        ])?;
        js.call(runtime, "agent", &[definition])
    }

    fn open(&self, providers: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let options = js.record(&[
            ("providers", js.array(providers)?),
            ("startupTimeoutMs", js.get(&self.timeouts, "startupTimeoutMs")?),
            ("closeTimeoutMs", js.get(&self.timeouts, "closeTimeoutMs")?),
        ])?;
        self.invoke("createAgentRuntime", &[options])
    }

    fn within(&self, value: J::Value) -> JsResult<J> {
        self.invoke("within", &[value, self.js.get(&self.timeouts, "caseTimeoutMs")?])
    }

    fn required(&self, state: &RefCell<Option<J::Value>>) -> JsResult<J> {
        state
            .borrow()
            .clone()
            .ok_or_else(|| self.js.error("Error", "dependent conformance case failed"))
    }
}
