mod effects;

use super::{Js, JsResult, overlay};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
    team_signals::{abortable, combine, optional_deadline},
};

pub(super) fn send<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("member", js.get(&args, "0")?),
        ("input", js.get(&args, "1")?),
        ("host", js.get(&args, "2")?),
        ("hooks", hooks),
    ])?;
    let remote = Remote { js, state };
    promise(js, |scope| remote.run(scope))
}

struct Remote<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Remote<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn put(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn member(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("member")?, key)
    }

    fn option(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("host")?, key)
    }

    fn helper(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, method, args)
    }

    fn admit(&self) -> JsResult<J, ()> {
        let js = self.js;
        let value = js.record(&[
            ("pending", self.member("pending")?),
            ("limit", self.option("maxMessages")?),
        ])?;
        if !js.truthy(&self.helper("agentPolicy", &[js.string("teamRemoteAdmit"), value])?) {
            let error = js.construct(
                &js.get(&self.get("hooks")?, "AgentSdkError")?,
                &[
                    js.string(crate::team::linked::PENDING_LIMIT.1),
                    js.string(crate::team::linked::PENDING_LIMIT.0),
                ],
            )?;
            return Err(js.throw(error));
        }
        Ok(())
    }

    fn claim(&self) -> JsResult<J> {
        let js = self.js;
        let controller = js.new_instance("AbortController", &[])?;
        let signal = combine(
            js,
            &[
                js.get(&self.get("input")?, "signal")?,
                self.option("lifecycle")?,
                js.get(&controller, "signal")?,
                optional_deadline(js, self.option("operationTimeoutMs")?)?,
            ],
        )?;
        js.call(&signal, "throwIfAborted", &[])?;
        self.put("signal", &signal)?;
        self.put("controller", &controller)?;
        let runtime = self.helper("requireTeamRuntime", &[])?;
        let task = js.call(&runtime, "teamRemoteTask", &[self.option("maxLinkedResultBytes")?])?;
        let release = js.opt_call(&self.get("host")?, "ownRemoteTask", &[signal])?;
        self.put("release", &release)?;
        js.call(&self.member("controllers")?, "add", &[controller])?;
        self.change_pending(1.0)?;
        self.put("previous", &self.member("tail")?)?;
        Ok(task)
    }

    fn change_pending(&self, delta: f64) -> JsResult<J, ()> {
        let js = self.js;
        let pending = js.numeric(&self.member("pending")?).unwrap_or_default();
        js.set(&self.get("member")?, "pending", &js.number(pending + delta))
    }

    async fn run(self, scope: Scope<J>) -> JsResult<J> {
        let js = self.js;
        self.admit()?;
        let task = self.claim()?;
        let pending = self.task(task)?;
        let operation = self.operation(pending)?;
        let swallow = js.function(move |_| Ok(js.undefined()))?;
        let tail = js.call(&operation, "then", &[swallow.clone(), swallow])?;
        js.set(&self.get("member")?, "tail", &tail)?;
        scope.wait_result(abortable(js, operation, &self.get("signal")?)).await
    }

    fn operation(&self, pending: J::Value) -> JsResult<J> {
        let js = self.js;
        let done = bind_callback(js, &self.state, move |[state, _, _]| js.get(&state, "result"))?;
        let failed = bind_callback(js, &self.state, move |[state, error, _]| {
            Self { js, state }.failed(error)
        })?;
        let cleanup = bind_callback(js, &self.state, move |[state, _, _]| Self { js, state }.cleanup())?;
        let outcome = js.call(&pending, "then", &[done, failed])?;
        js.call(&outcome, "finally", &[cleanup])
    }

    fn cleanup(&self) -> JsResult<J> {
        let js = self.js;
        self.change_pending(-1.0)?;
        js.call(&self.member("controllers")?, "delete", &[self.get("controller")?])?;
        let release = self.get("release")?;
        if !js.nullish(&release) {
            js.invoke(&release, &js.undefined(), &[])?;
        }
        Ok(js.undefined())
    }
}
