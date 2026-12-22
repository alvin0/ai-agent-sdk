use super::{Failover, Switch, index};
use crate::js_glue::{Js, JsResult, promise};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy)]
pub(super) enum Operation {
    List,
    Resolve,
    Prepare,
}

pub(super) struct Query<J: Js> {
    pub operation: Operation,
    pub provider: J::Value,
    pub model: J::Value,
    pub signal: J::Value,
    pub context: J::Value,
}

struct Discovery<J: Js> {
    failover: Rc<Failover<J>>,
    query: Query<J>,
    result: RefCell<Option<J::Value>>,
    error: RefCell<Option<J::Value>>,
    failure: RefCell<Option<J::Value>>,
}

impl<J: Js> Failover<J> {
    pub(super) fn discover(self: &Rc<Self>, query: Query<J>) -> JsResult<J> {
        let discovery = Rc::new(Discovery {
            failover: Rc::clone(self),
            query,
            result: RefCell::default(),
            error: RefCell::default(),
            failure: RefCell::default(),
        });
        promise::promise(self.js, move |scope| async move { discovery.run(&scope).await })
    }
}

impl<J: Js> Discovery<J> {
    async fn run(self: &Rc<Self>, scope: &promise::Scope<J>) -> JsResult<J> {
        let js = self.failover.js;
        let callbacks = self.callbacks()?;
        let kind = match self.query.operation {
            Operation::List => "list",
            Operation::Resolve => "resolve",
            Operation::Prepare => "prepare",
        };
        let plan = serde_json::json!({"kind": "discovery", "operation": kind, "order": self.failover.order()?});
        let task = self.failover.hook("modelStreamTask", &[js.string(&plan.to_string())])?;
        let host = self
            .failover
            .hook("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let config = js.record(&[("opaqueErrors", js.boolean(true))])?;
        if matches!(self.query.operation, Operation::Prepare) {
            js.define(&config, "describeCallbackError", &self.describe()?)?;
        }
        scope
            .wait_result(Ok(self.failover.hook("runRustTask", &[task, host, config])?))
            .await?;
        let result = self.result.take().unwrap_or_else(|| js.undefined());
        if js.nullish(&result) && matches!(self.query.operation, Operation::List) {
            js.array(&[])
        } else {
            Ok(result)
        }
    }

    fn callbacks(self: &Rc<Self>) -> JsResult<J> {
        let js = self.failover.js;
        let read = Rc::clone(self);
        let member = js.function(move |[member, _, _]| {
            let read = Rc::clone(&read);
            promise::promise(js, move |scope| async move { read.read_effect(&scope, &member).await })
        })?;
        let abort = Rc::clone(self);
        let aborted = js.function(move |_| {
            if matches!(abort.query.operation, Operation::Prepare) {
                let error = abort.error.take().unwrap_or_else(|| js.undefined());
                abort
                    .failure
                    .replace(Some(abort.failover.hook("normalizeModelFailure", &[error])?));
            }
            let value = js.opt_get(&abort.query.signal, "aborted")?;
            Ok(js.boolean(js.equal(&value, &js.boolean(true))))
        })?;
        let eligibility = Rc::clone(self);
        let eligible = js.function(move |_| Ok(js.boolean(eligibility.failover.eligible(&eligibility.failure()))))?;
        let cooldown = Rc::clone(self);
        let trip = js.function(move |[value, _, _]| {
            let member = index(js, &js.get(&value, "member")?)?;
            let selected = cooldown.next_member(&js.get(&value, "tried")?)?;
            cooldown.failover.trip(Switch {
                provider: cooldown.query.provider.clone(),
                member,
                failure: cooldown.failure(),
                next: selected,
            })?;
            Ok(js.undefined())
        })?;
        let callbacks = js.new_instance("Map", &[])?;
        for (name, callback) in [
            ("member", member),
            ("aborted", aborted),
            ("eligible", eligible),
            ("trip", trip),
        ] {
            js.call(&callbacks, "set", &[js.string(name), callback])?;
        }
        Ok(callbacks)
    }

    fn describe(self: &Rc<Self>) -> JsResult<J> {
        let state = Rc::clone(self);
        let js = self.failover.js;
        js.function(move |[kind, cause, _]| {
            if js.equal(&kind, &js.string("member")) {
                state.error.replace(Some(cause));
            }
            Ok(js.undefined())
        })
    }

    async fn read_effect(&self, scope: &promise::Scope<J>, member: &J::Value) -> JsResult<J> {
        let js = self.failover.js;
        let result = self.read(scope, index(js, member)?).await?;
        let present = !js.is_undefined(&result);
        self.result.replace(Some(result));
        Ok(if present { js.boolean(true) } else { js.null() })
    }

    fn next_member(&self, tried: &J::Value) -> JsResult<J, Option<u32>> {
        let js = self.failover.js;
        for next in self.failover.order()? {
            let found = js.call(tried, "includes", &[js.number(f64::from(next))])?;
            if !js.truthy(&found) {
                return Ok(Some(next));
            }
        }
        Ok(None)
    }

    fn failure(&self) -> J::Value {
        self.failure
            .borrow()
            .clone()
            .unwrap_or_else(|| self.failover.js.undefined())
    }

    async fn read(&self, scope: &promise::Scope<J>, index: u32) -> JsResult<J> {
        let js = self.failover.js;
        let member = self.failover.member(index)?;
        let adapter = js.get(&member, "adapter")?;
        if matches!(self.query.operation, Operation::List) {
            let method = js.get(&adapter, "listModels")?;
            let provider = js.get(&member, "provider")?;
            let call = js.invoke(&method, &adapter, &[provider, self.query.signal.clone()])?;
            let models = scope.wait_result(Ok(call)).await?;
            return self.rebase_catalog(&models);
        }
        let resolve = matches!(self.query.operation, Operation::Resolve);
        let method = js.get(&adapter, if resolve { "resolveModel" } else { "prepareCall" })?;
        let provider = js.get(&member, "provider")?;
        let model = js.get(&member, "model")?;
        let model = if js.nullish(&model) {
            self.query.model.clone()
        } else {
            model
        };
        let mut args = vec![provider, model, self.query.signal.clone()];
        if resolve {
            let result = scope.wait_result(Ok(js.invoke(&method, &adapter, &args)?)).await?;
            return self.rebase(result);
        }
        args.push(self.query.context.clone());
        let call = js.invoke(&method, &adapter, &args)?;
        let prepared = scope.wait_result(Ok(call)).await?;
        let model = self.rebase(js.get(&prepared, "model")?)?;
        let failover = Rc::clone(&self.failover);
        let context = self.query.context.clone();
        let stream = js.function(move |[options, invocation, _]| {
            let invocation = if js.is_undefined(&invocation) {
                context.clone()
            } else {
                invocation
            };
            failover.open(options, invocation, Some((index, prepared.clone())))
        })?;
        js.record(&[("model", model), ("stream", stream)])
    }

    fn rebase_catalog(&self, models: &J::Value) -> JsResult<J> {
        let js = self.failover.js;
        if js.equal(&js.get(models, "length")?, &js.number(0.0)) {
            return Ok(js.undefined());
        }
        let route = self.query.provider.clone();
        let rebase = js.function(move |[model, _, _]| {
            let result = js.object()?;
            js.spread(&result, model)?;
            js.set(&result, "provider", &route)?;
            Ok(result)
        })?;
        js.call(models, "map", &[rebase])
    }

    fn rebase(&self, model: J::Value) -> JsResult<J> {
        let js = self.failover.js;
        let result = js.object()?;
        js.spread(&result, model)?;
        js.set(&result, "provider", &self.query.provider)?;
        js.set(&result, "id", &self.query.model)?;
        Ok(result)
    }
}
