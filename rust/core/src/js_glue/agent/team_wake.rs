mod effects;

use super::{Js, JsResult, team_wake_state};
use crate::js_glue::{callback::bind_callback, promise::promise, team_signals::abortable};

pub(super) fn run<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let member = js.get(&args, "0")?;
    let signal = js.get(&args, "1")?;
    let host = js.get(&args, "2")?;
    let data = js.record(&[("member", member), ("signal", signal), ("host", host), ("hooks", hooks)])?;
    let wake = Wake { js, data };
    promise(js, |scope| async move {
        scope.wait_result(wake.task()).await?;
        Ok(js.undefined())
    })
}

struct Wake<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Wake<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.data, key, value)
    }

    fn helper(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, method, args)
    }

    fn member(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("member")?, key)
    }

    fn host(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, method, args)
    }

    fn wake(&self) -> JsResult<J, team_wake_state::Wake<J>> {
        team_wake_state::Wake::get(self.js, &self.get("member")?)
    }

    fn emit(&self, kind: &str, fields: &[(&str, J::Value)]) -> JsResult<J> {
        let js = self.js;
        let event = js.record(&[("type", js.string(kind)), ("member", self.member("name")?)])?;
        for (key, value) in fields {
            js.define(&event, key, value)?;
        }
        self.host("emit", &[event])
    }

    fn observe(&self, event: J::Value) -> JsResult<J> {
        self.host("observeAgentEvent", &[self.member("name")?, event])
    }

    fn task(&self) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.new_instance("Map", &[])?;
        for effect in [
            "pending",
            "waitForStart",
            "waitForIdle",
            "held",
            "requested",
            "answered",
            "recordAnswered",
            "emitStart",
            "runPending",
            "running",
            "recordResponse",
            "emitEnd",
            "emitError",
            "publishTerminal",
            "recordError",
            "cancelOne",
            "cancelRemaining",
        ] {
            let callback = bind_callback(js, &self.data, move |[data, value, _]| {
                Self { js, data }.effect(effect, value)
            })?;
            js.call(&callbacks, "set", &[js.string(effect), callback])?;
        }
        let capture = bind_callback(js, &self.data, move |[data, _, error]| {
            Self { js, data }.set("thrown", &error)?;
            Ok(js.boolean(false))
        })?;
        let options = js.record(&[
            ("signal", self.get("signal")?),
            ("settleAfterAbort", js.boolean(true)),
            ("opaqueErrors", js.boolean(true)),
            ("captureCallbackError", capture),
        ])?;
        let runtime = self.helper("requireTeamRuntime", &[])?;
        let task = js.call(&runtime, "teamWakeTask", &[])?;
        let host = self.helper("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        self.helper("runRustTask", &[task, host, options])
    }
}
