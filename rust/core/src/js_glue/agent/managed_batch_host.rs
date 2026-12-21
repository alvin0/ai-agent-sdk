mod worker;

use super::{Js, JsResult};
use crate::js_glue::{callback::bind_callback, promise::promise};

pub(super) fn run<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let mode = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let state = js.record(&[
        ("first", js.get(&args, "1")?),
        ("callbacks", js.get(&args, "2")?),
        ("host", js.get(&args, "3")?),
        ("hooks", hooks),
    ])?;
    if mode == "worker" {
        return worker::run(js, state);
    }
    let batch = Batch { js, state };
    promise(js, |scope| async move { scope.wait_result(batch.spawn()).await })
}

struct Batch<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Batch<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn policy(&self, operation: &str, facts: J::Value, effect: J::Value) -> JsResult<J> {
        self.call("hooks", "agentPolicy", &[self.js.string(operation), facts, effect])
    }

    fn item(&self, array: &str, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let index = js.global_call("String", &[index])?;
        js.get(&self.get(array)?, &js.text(&index).unwrap_or_default())
    }

    fn push(&self, key: &str, item: J::Value) -> JsResult<J> {
        self.call(key, "push", &[item])?;
        Ok(self.js.undefined())
    }

    fn spawn(&self) -> JsResult<J> {
        let js = self.js;
        js.set(&self.state, "reserved", &js.new_instance("Set", &[])?)?;
        for key in ["resolved", "prepared", "warnings"] {
            js.set(&self.state, key, &js.array(&[])?)?;
        }
        let effect = bind_callback(js, &self.state, move |[state, name, value]| {
            Batch { js, state }.effect(&js.text(&name).unwrap_or_default(), value)
        })?;
        let plan = self.policy(
            "teamManagedBatchReserve",
            js.get(&self.get("first")?, "length")?,
            effect,
        )?;
        let start = bind_callback(js, &self.state, move |[state, queued, index]| {
            let batch = Batch { js, state };
            promise(js, |scope| async move {
                scope.wait_result(batch.start(queued, index)).await
            })
        })?;
        let started = js.call(&plan, "map", &[start])?;
        js.call(&js.global_value("Promise")?, "all", &[started])
    }

    fn start(&self, queued: J::Value, index: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&queued) {
            return self.call(
                "host",
                "start",
                &[self.item("prepared", index.clone())?, self.item("warnings", index)?],
            );
        }
        let target = js.get(&self.item("resolved", index.clone())?, "name")?;
        self.call("callbacks", "queued", std::slice::from_ref(&target))?;
        self.call(
            "host",
            "enqueue",
            &[self.item("prepared", index.clone())?, self.item("warnings", index)?],
        )?;
        js.record(&[("target", target), ("status", js.string("queued"))])
    }

    fn effect(&self, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "maxWorkers" | "busy" | "maxQueued" | "queued" => js.get(&self.get("host")?, name),
            "collectNames" => self.collect_names(),
            "resolve" => {
                let request = self.call("host", "resolve", &[self.item("first", value)?, self.get("reserved")?])?;
                self.push("resolved", request.clone())?;
                self.call("reserved", "add", &[js.get(&request, "name")?])?;
                js.get(&request, "name")
            }
            "check" => self.call("host", "check", &[self.item("resolved", value)?]),
            "prepare" => {
                let prepared = self.call(
                    "host",
                    "prepare",
                    &[
                        self.item("resolved", js.get(&value, "index")?)?,
                        js.get(&value, "queued")?,
                    ],
                )?;
                self.push("prepared", prepared)
            }
            "warnings" => self.push(
                "warnings",
                self.call("host", "warnings", &[self.item("prepared", value)?])?,
            ),
            "reserved" => self.call("callbacks", "reserved", &[value]),
            "finish" => self.call("host", "finish", &[self.item("prepared", value)?]),
            "reject" => self.call(
                "host",
                "rejected",
                &[
                    self.item("first", js.get(&value, "index")?)?,
                    js.get(&value, "reason")?,
                    js.get(&value, "code")?,
                ],
            ),
            _ => Err(js.error("Error", "Unknown managed batch admission effect")),
        }
    }

    fn collect_names(&self) -> JsResult<J> {
        let js = self.js;
        for request in js.elements(&self.get("first")?)? {
            if !js.is_undefined(&js.get(&request, "name")?) {
                self.call("reserved", "add", &[js.get(&request, "name")?])?;
            }
        }
        Ok(js.undefined())
    }
}
