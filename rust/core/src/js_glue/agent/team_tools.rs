mod templates;

use super::{Js, JsResult, overlay};
use crate::js_glue::{callback::bind_callback, promise::promise};

pub(super) fn connect<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let host = js.get(&args, "0")?;
    let sender = js.get(&args, "1")?;
    let access = js.get(&args, "2")?;
    let when_idle = js.get(&args, "3")?;
    js.call(&host, "assertActive", &[])?;
    let name = js.call(&hooks, "memberName", std::slice::from_ref(&sender))?;
    let state = js.record(&[
        ("host", host),
        ("hooks", hooks),
        ("name", name),
        ("sender", sender),
        ("idle", when_idle),
    ])?;
    Tools { js, state }.make(js.is_undefined(&access) || js.equal(&access, &js.string("full")))
}

struct Tools<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Tools<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn helper(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, method, args)
    }

    fn host(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, method, args)
    }

    fn make(&self, coordinating: bool) -> JsResult<J> {
        let js = self.js;
        let templates = self.templates()?;
        let list = self.bind(js.get(&templates, "list")?, "list")?;
        let result = self.helper("resultTool", &[self.get("host")?])?;
        let result = self.helper("markValidatedControl", &[result])?;
        let send = self.bind(js.get(&templates, "send")?, "send")?;
        let mut tools = vec![list, result, send];
        if coordinating {
            tools.push(self.bind(js.get(&templates, "followup")?, "followup")?);
            tools.push(self.bind(self.wait_template()?, "wait")?);
        }
        js.call(&js.global_value("Object")?, "freeze", &[js.array(&tools)?])
    }

    fn bind(&self, template: J::Value, kind: &'static str) -> JsResult<J> {
        let js = self.js;
        let execute = bind_callback(js, &self.state, move |[state, args, ctx]| {
            Self { js, state }.execute(kind, args, ctx)
        })?;
        let tool = overlay(js, template, &[("execute", execute)])?;
        let frozen = js.call(&js.global_value("Object")?, "freeze", &[tool])?;
        self.helper("markValidatedControl", &[frozen])
    }

    fn execute(self, kind: &str, args: J::Value, ctx: J::Value) -> JsResult<J> {
        let js = self.js;
        match kind {
            "list" => {
                let status_only = js.get(&self.get("hooks")?, "statusOnly")?;
                js.call(&self.host("members", &[])?, "map", &[status_only])
            }
            "wait" => {
                let owner = self.get("host")?;
                let when_idle = self.get("idle")?;
                let owner = if js.is_undefined(&when_idle) {
                    owner
                } else {
                    overlay(js, owner, &[("whenIdle", when_idle)])?
                };
                let caller = js.record(&[("name", self.get("name")?), ("sender", self.get("sender")?)])?;
                self.helper("executeTeamWait", &[owner, caller, args, ctx])
            }
            "send" => promise(js, |scope| async move {
                let request = js.record(&[
                    ("from", self.get("name")?),
                    ("target", js.get(&args, "target")?),
                    ("message", js.get(&args, "message")?),
                    ("delivery", js.string("quiet")),
                    ("signal", js.get(&ctx, "signal")?),
                ])?;
                scope.wait_result(self.host("sendMessage", &[request])).await
            }),
            _ => promise(js, |scope| async move {
                scope
                    .wait_result(self.host(
                        "followup",
                        &[
                            self.get("name")?,
                            js.get(&args, "target")?,
                            js.get(&args, "message")?,
                            js.get(&ctx, "signal")?,
                        ],
                    ))
                    .await
            }),
        }
    }
}
