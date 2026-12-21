use super::{Delivery, Js, JsResult, bind_callback, pending_method, resolved};
use crate::js_glue::{callback::callback_with, promise::promise};

pub(super) fn bind<J: Js>(host: &Delivery<J>, batch: J::Value, source: J::Value, resources: J::Value) -> JsResult<J> {
    let js = host.js;
    let lease = js.construct(&js.get(&host.api, "RuntimeLeaseState")?, &[])?;
    let state = js.record(&[
        ("api", host.api.clone()),
        ("lease", lease),
        ("attempts", js.array(&[])?),
        ("batch", batch),
        ("source", source),
        ("resources", resources),
    ])?;
    let prepared = host.call("isPreparedBatch", &[js.get(&state, "batch")?]);
    let policy = prepared.and_then(|prepared| {
        let effect = bind_callback(js, &state, move |[state, kind, input]| {
            let checkpoint = Checkpoint::new(js, state)?;
            checkpoint.capture(&kind, input)
        })?;
        host.policy("checkpointValidate", prepared, effect)
    });
    if let Err(error) = policy {
        js.caught(error)?;
        return Err(host.invalid());
    }
    let facade = js.object()?;
    let seal = bind_callback(js, &state, move |[state, _, _]| Checkpoint::new(js, state)?.seal())?;
    let run = callback_with(js, &state, move |js, state, args| {
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        Checkpoint::new(js, state)?.run(arg(0), arg(1), arg(2))
    })?;
    js.set(&facade, "seal", &seal)?;
    js.set(&facade, "run", &run)?;
    Ok(facade)
}

struct Checkpoint<J: Js> {
    host: Delivery<J>,
    state: J::Value,
}

impl<J: Js> Checkpoint<J> {
    fn new(js: J, state: J::Value) -> JsResult<J, Self> {
        Ok(Self {
            host: Delivery {
                js,
                api: js.get(&state, "api")?,
            },
            state,
        })
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.host.js.get(&self.state, key)
    }

    fn capture(&self, kind: &J::Value, index: J::Value) -> JsResult<J> {
        let js = self.host.js;
        if js.equal(kind, &js.string("length")) {
            let registrations = self.host.call("arrayData", &[self.get("source")?, index])?;
            js.set(&self.state, "registrations", &registrations)?;
            return js.get(&registrations, "length");
        }
        let row = at(js, self.get("registrations")?, index)?;
        if js.equal(kind, &js.string("id")) {
            return js.get(&js.get(&row, "exporter")?, "id");
        }
        let attempt = super::attempt::bind(&self.host, self.get("batch")?, row, self.get("resources")?)?;
        js.call(&self.get("attempts")?, "push", &[attempt])?;
        Ok(js.undefined())
    }

    fn seal(&self) -> JsResult<J> {
        let js = self.host.js;
        if js.truthy(&js.call(&self.get("lease")?, "seal", &[])?) {
            for attempt in js.elements(&self.get("attempts")?)? {
                js.call(&attempt, "seal", &[])?;
            }
        }
        Ok(js.undefined())
    }

    fn open(&self) -> JsResult<J, bool> {
        let js = self.host.js;
        Ok(js.truthy(&js.call(&self.get("lease")?, "isOpen", &[])?))
    }

    fn run(self, deadline: J::Value, caller: J::Value, defer: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let pending = self.get("pending")?;
        if !js.is_undefined(&pending) {
            return Ok(pending);
        }
        if !self.open()? {
            let callback = js.function(move |[row, _, _]| metadata(js, &row))?;
            let rows = js.call(&self.get("registrations")?, "map", &[callback])?;
            let report = self.host.policy("checkpointClosed", rows, js.undefined())?;
            return resolved(js, self.host.freeze(report)?);
        }
        pending_method(js, self.state.clone(), move |scope| async move {
            let data = js.record(&[
                ("state", self.state.clone()),
                ("deadline", deadline),
                ("caller", caller),
                ("defer", defer),
            ])?;
            let callback = bind_callback(js, &data, move |[data, input, _]| checkpoint_effect(js, data, input))?;
            let task = self.host.call(
                "compositionTask",
                &[
                    js.string("deliveryCheckpoint"),
                    js.get(&self.get("attempts")?, "length")?,
                    js.string("checkpoint"),
                    callback,
                ],
            );
            self.host.freeze(scope.wait_result(task).await?)
        })
    }

    async fn run_effect(&self, scope: super::Scope<J>, data: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.host.js;
        if js.equal(&js.get(&input, "0")?, &js.string("sealed")) {
            return Ok(js.boolean(!self.open()?));
        }
        let index = js.get(&input, "1")?;
        let attempt = at(js, self.get("attempts")?, index.clone())?;
        let defer = js.get(&data, "defer")?;
        let deferred = !js.nullish(&defer)
            && js.equal(
                &js.invoke(&defer, &js.undefined(), std::slice::from_ref(&index))?,
                &js.boolean(true),
            );
        let report = if deferred {
            js.call(&attempt, "current", &[])?
        } else {
            let pending = js.call(
                &attempt,
                "send",
                &[js.get(&data, "deadline")?, js.get(&data, "caller")?],
            );
            scope.wait_result(pending).await?
        };
        let row = at(js, self.get("registrations")?, index)?;
        js.array(&[metadata(js, &row)?, report])
    }
}

fn checkpoint_effect<J: Js>(js: J, data: J::Value, input: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let checkpoint = Checkpoint::new(js, js.get(&data, "state")?)?;
        checkpoint.run_effect(scope, data, input).await
    })
}

fn at<J: Js>(js: J, source: J::Value, index: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Reflect")?, "get", &[source, index])
}

fn metadata<J: Js>(js: J, row: &J::Value) -> JsResult<J> {
    js.array(&[js.get(row, "requirement")?, js.get(row, "boundary")?])
}
