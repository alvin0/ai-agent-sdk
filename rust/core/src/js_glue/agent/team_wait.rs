mod race;

use super::{Js, JsResult};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn run<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let host = js.get(&args, "0")?;
    let caller = js.get(&args, "1")?;
    let args_value = js.get(&args, "2")?;
    let context = js.get(&args, "3")?;
    let wait = Wait { js, host, hooks };
    promise(js, |scope| wait.run_wait(scope, [caller, args_value, context]))
}

struct Wait<J: Js> {
    js: J,
    host: J::Value,
    hooks: J::Value,
}

impl<J: Js> Wait<J> {
    fn now(&self) -> JsResult<J, f64> {
        let js = self.js;
        Ok(js
            .numeric(&js.call(&js.global_value("Date")?, "now", &[])?)
            .unwrap_or_default())
    }

    fn host(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.host, name, args)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn budget(&self, requested: J::Value) -> JsResult<J> {
        let js = self.js;
        let requested = if js.is_undefined(&requested) {
            js.null()
        } else {
            self.hook("timeoutValue", &[requested])?
        };
        let effect = bind_callback(js, &self.host, move |[host, fact, _]| {
            if js.equal(&fact, &js.string("minimum")) {
                return js.get(&host, "minWaitTimeoutMs");
            }
            let max = js.get(&host, "waitTimeoutMs")?;
            Ok(if js.nullish(&max) { js.null() } else { max })
        })?;
        let budget = self.hook("agentPolicy", &[js.string("teamWaitBudget"), requested, effect])?;
        Ok(if js.nullish(&budget) { js.undefined() } else { budget })
    }

    async fn run_wait(self, scope: Scope<J>, [caller, args, context]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let name = js.get(&caller, "name")?;
        let sender = js.get(&caller, "sender")?;
        let targets = js.get(&args, "targets")?;
        let budget = self.budget(js.get(&args, "timeoutMs")?)?;
        let release = self.host("beginWait", &[name.clone(), targets.clone()])?;
        let started = self.now()?;
        let capture = self.host("captureResults", &[name, targets.clone()])?;
        let finished = js.new_instance("AbortController", &[])?;
        let job = js.record(&[
            ("sender", sender),
            ("targets", targets),
            ("budget", budget),
            ("started", js.number(started)),
            ("capture", capture.clone()),
            ("finished", finished.clone()),
            ("context", context),
        ])?;
        let result = self.execute(&scope, &job).await;
        if result.is_err() {
            let rollback = js
                .call(&capture, "close", &[])
                .and_then(|_| js.call(&capture, "release", &[]));
            if let Err(error) = rollback {
                js.call(&finished, "abort", &[])?;
                js.call(&capture, "close", &[])?;
                js.invoke(&release, &js.undefined(), &[])?;
                return Err(error);
            }
        }
        js.call(&finished, "abort", &[])?;
        js.call(&capture, "close", &[])?;
        js.invoke(&release, &js.undefined(), &[])?;
        result
    }

    async fn execute(&self, scope: &Scope<J>, job: &J::Value) -> JsResult<J> {
        let js = self.js;
        let steer = js.new_instance("AbortController", &[])?;
        let sender = self.hook("memberName", &[js.get(job, "sender")?])?;
        let member = self.host("member", &[sender])?;
        if !js.is_undefined(&member) {
            js.set(&member, "steerController", &steer)?;
        }
        let steer_signal = js.get(&steer, "signal")?;
        let settled = self.race(scope, job, [&member, &steer, &steer_signal]).await?;
        js.call(&js.get(&js.get(job, "context")?, "signal")?, "throwIfAborted", &[])?;
        let outcome = self.hook(
            "agentPolicy",
            &[
                js.string("teamWaitOutcome"),
                js.record(&[
                    ("steered", js.get(&steer_signal, "aborted")?),
                    ("settled", js.boolean(!js.is_undefined(&settled))),
                    ("bounded", js.boolean(!js.is_undefined(&js.get(job, "budget")?))),
                ])?,
            ],
        )?;
        self.reply(job, outcome, settled)
    }

    fn reply(&self, job: &J::Value, outcome: J::Value, settled: J::Value) -> JsResult<J> {
        let js = self.js;
        let set = js.new_instance("Set", &[js.get(job, "targets")?])?;
        let filter = bind_callback(js, &set, move |[set, member, _]| {
            js.call(&set, "has", &[js.get(&member, "name")?])
        })?;
        let agents = js.call(&self.host("members", &[])?, "filter", &[filter])?;
        let agents = js.call(&agents, "map", &[js.get(&self.hooks, "statusOnly")?])?;
        let result = js.record(&[
            ("agents", agents),
            ("results", js.call(&js.get(job, "capture")?, "take", &[])?),
            (
                "settled",
                if js.truthy(&js.get(&outcome, "settled")?) {
                    settled
                } else {
                    js.null()
                },
            ),
            ("timedOut", js.get(&outcome, "timedOut")?),
        ])?;
        if js.truthy(&js.get(&outcome, "interrupted")?) {
            js.define(&result, "interrupted", &js.boolean(true))?;
        }
        let budget = js.get(job, "budget")?;
        let waited = if js.nullish(&budget) {
            js.number(self.now()? - js.numeric(&js.get(job, "started")?).unwrap_or_default())
        } else {
            budget
        };
        js.define(&result, "waitedMs", &waited)?;
        Ok(result)
    }
}
