use super::{Js, JsResult, Scope, Wait, bind_callback, promise};
use crate::js_glue::{
    promise::Deferred,
    team_signals::{combine, optional_deadline},
};

impl<J: Js> Wait<J> {
    pub(super) async fn race(
        &self,
        scope: &Scope<J>,
        job: &J::Value,
        [member, steer, steer_signal]: [&J::Value; 3],
    ) -> JsResult<J> {
        let js = self.js;
        let budget = js.get(job, "budget")?;
        let signal = combine(
            js,
            &[
                js.get(&js.get(job, "context")?, "signal")?,
                optional_deadline(js, budget.clone())?,
                steer_signal.clone(),
                js.get(&js.get(job, "finished")?, "signal")?,
            ],
        )?;
        let expiry = Deferred::new(js)?;
        let timer = if let Some(delay) = js.numeric(&budget) {
            js.timer(delay, &expiry.resolve)?
        } else {
            js.undefined()
        };
        let interrupted = Deferred::new(js)?;
        let resolve = bind_callback(js, &interrupted.resolve, move |[resolve, _, _]| {
            js.invoke(&resolve, &js.undefined(), &[])
        })?;
        js.listen(steer_signal, &resolve)?;
        let outcome = self.settled(job, signal).and_then(|joined| {
            js.call(
                &js.global_value("Promise")?,
                "race",
                &[js.array(&[joined, expiry.promise, interrupted.promise])?],
            )
        });
        let outcome = scope.wait_result(outcome).await;
        js.clear_timer(timer)?;
        js.unlisten(steer_signal, &resolve)?;
        if !js.nullish(member) && js.equal(&js.get(member, "steerController")?, steer) {
            js.set(member, "steerController", &js.undefined())?;
        }
        outcome
    }

    fn settled(&self, job: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = self.host.clone();
        let targets = js.get(job, "targets")?;
        let data = js.record(&[("host", host), ("signal", signal)])?;
        let each = bind_callback(js, &data, move |[data, target, _]| {
            promise(js, |scope| async move {
                let host = js.get(&data, "host")?;
                scope
                    .wait_result(js.call(&host, "whenIdle", &[target.clone(), js.get(&data, "signal")?]))
                    .await?;
                Ok(target)
            })
        })?;
        let waits = js.call(&targets, "map", &[each])?;
        let all = js.call(&js.global_value("Promise")?, "all", &[waits])?;
        let success = bind_callback(js, &targets, move |[targets, _, _]| Ok(targets))?;
        let failure = js.function(move |_| Ok(js.undefined()))?;
        js.call(&all, "then", &[success, failure])
    }
}
