mod http;
mod llm;
mod native;
mod native_plugin;
mod runtime;
mod signal;
mod surface;
pub(super) mod task_host;
mod validation;
mod workflows;

use super::{Js, JsResult, Type, callback::callback_with};
use crate::decision::QuestionKind;
use crate::js_glue::promise::{Scope, promise};

#[derive(Clone)]
struct Decision<J: Js> {
    js: J,
    api: J::Value,
}

pub(super) fn factory<J: Js>(js: J, api: J::Value, bridge: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("hooks", api),
        ("bridge", bridge),
        ("snapshots", js.new_instance("WeakSet", &[])?),
        ("questions", js.new_instance("WeakSet", &[])?),
        ("inputs", js.new_instance("WeakSet", &[])?),
        ("results", js.new_instance("WeakMap", &[])?),
        ("logger", http::null_logger(js)?),
    ])?;
    callback_with(js, &state, |js, api, args| {
        let name = argument(js, args, 0);
        Decision { js, api }.dispatch(&js.text(&name).unwrap_or_default(), args.get(1..).unwrap_or_default())
    })
}

fn argument<J: Js>(js: J, args: &[J::Value], i: usize) -> J::Value {
    args.get(i).cloned().unwrap_or_else(|| js.undefined())
}

impl<J: Js> Decision<J> {
    fn dispatch(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let first = argument(js, args, 0);
        let second = || argument(js, args, 1);
        let third = || argument(js, args, 2);
        match name {
            "question" => {
                let kind = js
                    .text(&first)
                    .as_deref()
                    .and_then(QuestionKind::parse)
                    .ok_or_else(|| js.error("TypeError", "Unknown decision question kind"))?;
                let detail = third();
                let supplied = !js.is_undefined(&detail);
                js.record(&kind.fields(|name| js.string(name), [second(), detail], supplied))
            }
            "runtime" => self.runtime(first),
            "llmCreate" => self.llm_create(first),
            "llmPlugin" => self.llm_plugin(first, second(), third()),
            "llmRetry" | "llmPrepare" | "llmEvaluate" | "llmList" | "llmResolve" => {
                self.llm(name, first, args.get(1..).unwrap_or_default())
            }
            "nativePlugin" => native_plugin::define(js, first, second(), third()),
            "nativeCreate" => {
                let state = self.provider_create(first, second())?;
                js.set(&state, "owner", &third())?;
                Ok(state)
            }
            "nativeRetry" | "nativePrepare" | "nativeEvaluate" | "nativeList" | "nativeResolve" => {
                self.provider(name, first, args.get(1..).unwrap_or_default())
            }
            "http" => self.http_dispatch(first, second(), third()),
            "batch" => self.batch(first, second(), third()),
            "workflow" => self.workflow(first, second()),
            "checkAbort" => {
                self.check_abort(&first)?;
                Ok(js.undefined())
            }
            "abortable" => self.abortable(first, second()),
            "cancelReason" => self.cancel_reason(&first),
            "normalizedSignal" => self.normalized_signal(first),
            "forwardAbort" => self.forward_abort(&first, &second()),
            "snapshotJson" => self.snapshot_json(first, second()),
            "freezeJson" => self.freeze_json(first),
            "snapshotModel" => self.snapshot_model(first),
            "snapshotInput" => self.snapshot_input(first, second()),
            "bindInput" => self.bind_input(first, second()),
            "validateResult" => self.validate_result(first, second(), (third(), false)),
            "adapterResult" => self.validate_result(first, second(), (js.undefined(), true)),
            "adoptResult" => self.adopt_result(first, second(), third()),
            _ => self
                .surface(name, args)
                .unwrap_or_else(|| Err(js.error("TypeError", "Unknown decision JavaScript operation"))),
        }
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.get(&self.api, "hooks")?, name, args)
    }

    fn policy(&self, operation: &str, input: J::Value) -> JsResult<J> {
        self.js.call(
            &self.js.get(&self.api, "bridge")?,
            "policy",
            &[self.js.string(operation), input],
        )
    }

    fn timeout(&self, name: &str, value: J::Value, plain: bool) -> JsResult<J> {
        let js = self.js;
        self.policy(
            "timeout",
            js.record(&[
                ("name", js.string(name)),
                ("value", value),
                ("plainError", js.boolean(plain)),
            ])?,
        )
    }

    fn identifier(&self, value: J::Value, label: &str) -> JsResult<J> {
        self.policy(
            "identifier",
            self.js.array(&[value, self.js.string(label), self.js.boolean(false)])?,
        )
    }

    fn model_error(&self, message: &str, code: &str) -> JsResult<J> {
        let js = self.js;
        js.construct(
            &js.get(&js.get(&self.api, "hooks")?, "ModelError")?,
            &[js.string(message), js.string(code)],
        )
    }

    fn error(&self, message: &str, code: &str) -> J::Error {
        match self.model_error(message, code) {
            Ok(value) => self.js.throw(value),
            Err(error) => error,
        }
    }

    fn run(&self, input: J::Value, host: J::Value, signal: J::Value) -> JsResult<J> {
        self.js
            .call(&self.js.get(&self.api, "bridge")?, "run", &[input, host, signal])
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn method(
        &self,
        state: &J::Value,
        call: impl Fn(Self, J::Value, &[J::Value]) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        let js = self.js;
        let data = js.record(&[("api", self.api.clone()), ("state", state.clone())])?;
        callback_with(js, &data, move |js, data, args| {
            call(
                Self {
                    js,
                    api: js.get(&data, "api")?,
                },
                js.get(&data, "state")?,
                args,
            )
        })
    }

    async fn await_cancelled(&self, scope: &Scope<J>, pending: JsResult<J>, cancel: &J::Value) -> JsResult<J> {
        let result = scope.wait_result(pending).await;
        self.js.call(cancel, "close", &[])?;
        result
    }
}

fn default<J: Js>(js: J, value: J::Value, fallback: impl FnOnce() -> J::Value) -> J::Value {
    if js.is_undefined(&value) { fallback() } else { value }
}

fn nullish<J: Js>(js: J, value: J::Value, fallback: impl FnOnce() -> J::Value) -> J::Value {
    if js.nullish(&value) { fallback() } else { value }
}

const NO_DEADLINE: f64 = 2_147_483_647.0;
