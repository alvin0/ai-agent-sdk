use super::{Journal, Js, JsResult, Scope, callback_map, check_abort, ignore, promise};
use crate::js_glue::{callback::bind_callback, promise::race_abort};

impl<J: Js> Journal<J> {
    pub(super) async fn export(self, _scope: Scope<J>, batch: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        self.policy("available", js.null())?;
        check_abort(js, &signal)?;
        let batch = self.hook("captureBatch", &[batch])?;
        let batch_id = js.get(&batch, "batchId")?;
        let keys = js.get(&batch, "keys")?;
        let claim = self.policy(
            "claimBatch",
            js.record(&[
                ("batchId", batch_id.clone()),
                ("keys", keys),
                ("payloadHash", js.get(&batch, "payloadHash")?),
            ])?,
        )?;
        let id = js.get(&claim, "id")?;
        let token = js.record(&[("batchId", batch_id), ("id", id.clone())])?;
        let receipt = if js.equal(&js.get(&claim, "kind")?, &js.string("join")) {
            js.call(&self.get("deliveries")?, "get", &[id])?
        } else {
            self.create_receipt(token.clone(), batch, js.get(&claim, "previous")?)?
        };
        self.wait_for_delivery(token, receipt, signal)
    }

    fn create_receipt(&self, token: J::Value, batch: J::Value, previous: J::Value) -> JsResult<J> {
        let js = self.js;
        let controller = js.new_instance("AbortController", &[])?;
        let signal = js.get(&controller, "signal")?;
        let journal = self.clone();
        let pending = promise(js, |scope| journal.deliver(scope, batch, (previous, signal)))?;
        let receipt = js.record(&[("promise", pending.clone()), ("controller", controller)])?;
        js.call(
            &self.get("deliveries")?,
            "set",
            &[js.get(&token, "id")?, receipt.clone()],
        )?;
        let settled = |ok| {
            let data = js.record(&[("journal", self.data.clone()), ("token", token.clone())])?;
            bind_callback(js, &data, move |[data, _, _]| {
                let journal = Self {
                    js,
                    data: js.get(&data, "journal")?,
                };
                journal.settle_receipt(js.get(&data, "token")?, ok)
            })
        };
        js.call(&pending, "then", &[settled(true)?, settled(false)?])?;
        Ok(receipt)
    }

    fn settle_receipt(&self, token: J::Value, ok: bool) -> JsResult<J> {
        let js = self.js;
        let value = js.record(&[("success", js.boolean(ok))])?;
        js.spread(&value, token.clone())?;
        if js.truthy(&self.policy("settleBatch", value)?) {
            js.call(&self.get("deliveries")?, "delete", &[js.get(&token, "id")?])?;
        }
        Ok(js.undefined())
    }

    async fn deliver(self, scope: Scope<J>, batch: J::Value, (previous, signal): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        if !js.nullish(&previous) {
            let receipt = js.call(&self.get("deliveries")?, "get", &[previous])?;
            let pending = js.opt_get(&receipt, "promise")?;
            let pending = if js.is_undefined(&pending) {
                pending
            } else {
                ignore(js, &pending)?
            };
            scope.wait_result(Ok(pending)).await?;
        }
        let bound = js.record(&[
            ("journal", self.data.clone()),
            ("batch", batch.clone()),
            ("signal", signal),
        ])?;
        let effect = |name| {
            bind_callback(js, &bound, move |[data, _, _]| {
                let journal = Self {
                    js,
                    data: js.get(&data, "journal")?,
                };
                journal.delivery_effect(&data, name)
            })
        };
        let callbacks = callback_map(
            js,
            &[
                ("journal.stage", effect("stage")?),
                ("journal.checkAbort", effect("abort")?),
                ("journal.enqueue", effect("enqueue")?),
            ],
        )?;
        scope
            .wait_result(self.hook("task", &[js.string("journal.deliver"), js.null(), callbacks]))
            .await?;
        js.get(&batch, "acknowledgment")
    }

    fn delivery_effect(&self, data: &J::Value, name: &str) -> JsResult<J> {
        let js = self.js;
        match name {
            "stage" => {
                let items = js.get(&js.get(data, "batch")?, "items")?;
                let stage = self.bind(move |journal, args| journal.stage(super::arg(js, args, 0)))?;
                let pending = js.call(&items, "map", &[stage])?;
                js.call(&js.global_value("Promise")?, "all", &[pending])
            }
            "abort" => check_abort(js, &js.get(data, "signal")?),
            _ => {
                let keys = js.get(&js.get(data, "batch")?, "keys")?;
                self.enqueue(move |scope, journal| async move {
                    scope.wait_result(journal.task("commit", keys, js.undefined())).await?;
                    Ok(js.undefined())
                })
            }
        }
    }

    fn wait_for_delivery(&self, token: J::Value, receipt: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        self.policy("waitBatch", token.clone())?;
        let data = js.record(&[
            ("journal", self.data.clone()),
            ("token", token),
            ("receipt", receipt.clone()),
            ("signal", signal.clone()),
            ("waiting", js.boolean(true)),
        ])?;
        let leave = bind_callback(js, &data, move |[data, _, _]| {
            Self {
                js,
                data: js.get(&data, "journal")?,
            }
            .leave_delivery(&data)
        })?;
        js.listen(&signal, &leave)?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            js.invoke(&leave, &js.undefined(), &[])?;
        }
        let pending = js.get(&receipt, "promise")?;
        let wait = race_abort(js, &pending, signal.clone(), "journal export aborted");
        promise(js, |scope| async move {
            let result = scope.wait_result(wait).await;
            js.unlisten(&signal, &leave)?;
            js.invoke(&leave, &js.undefined(), &[])?;
            result
        })
    }

    fn leave_delivery(&self, data: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(data, "waiting")?) {
            js.set(data, "waiting", &js.boolean(false))?;
            if js.truthy(&self.policy("leaveBatch", js.get(data, "token")?)?) {
                let controller = js.get(&js.get(data, "receipt")?, "controller")?;
                let signal = js.get(data, "signal")?;
                js.call(&controller, "abort", &[js.get(&signal, "reason")?])?;
            }
        }
        Ok(js.undefined())
    }
}
