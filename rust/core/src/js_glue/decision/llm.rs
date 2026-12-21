mod stream;

use super::{Decision, Js, JsResult, NO_DEADLINE, Type, argument, nullish, promise};
use crate::js_glue::promise::Scope;

const RUBRIC: [&str; 3] = ["outputFormat", "tools", "toolChoice"];

impl<J: Js> Decision<J> {
    pub(super) fn llm_create(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let adapter = js.get(&options, "adapter")?;
        let output_mode = js.get(&options, "outputMode")?;
        let evidence = js.get(&options, "evidence")?;
        let generation = js.get(&options, "generation")?;
        let max = js.get(&options, "maxResponseBytes")?;
        let valid = js.type_of(&js.opt_get(&adapter, "prepareCall")?) == Type::Function
            && js.type_of(&js.opt_get(&adapter, "stream")?) == Type::Function;
        let generation = if js.is_undefined(&generation) {
            generation
        } else {
            self.snapshot_json(generation, js.undefined())?
        };
        let config = self.policy(
            "llmOptions",
            js.record(&[
                ("adapter", js.boolean(valid)),
                ("outputMode", output_mode),
                ("evidence", evidence),
                ("generation", generation),
                ("maxResponseBytes", max),
            ])?,
        )?;
        js.record(&[
            ("adapter", adapter),
            ("config", config),
            ("rubrics", js.new_instance("WeakMap", &[])?),
        ])
    }

    pub(super) fn llm(&self, method: &str, state: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let first = argument(js, args, 0);
        let second = argument(js, args, 1);
        if method == "llmRetry" {
            return js.call(&js.get(&state, "adapter")?, "providerRetryPolicy", &[first]);
        }
        let driver = self.clone();
        let third = argument(js, args, 2);
        let fourth = argument(js, args, 3);
        let operation = method.to_owned();
        promise(js, |scope| async move {
            match operation.as_str() {
                "llmEvaluate" => driver.llm_evaluate(scope, state, (first, second)).await,
                "llmPrepare" => driver.llm_prepare(scope, state, [first, second, third, fourth]).await,
                operation => {
                    driver
                        .llm_catalog(scope, &state, (operation, [first, second, third]))
                        .await
                }
            }
        })
    }

    async fn llm_catalog(&self, scope: Scope<J>, state: &J::Value, (name, args): (&str, [J::Value; 3])) -> JsResult<J> {
        let js = self.js;
        let adapter = js.get(state, "adapter")?;
        let [first, second, third] = args;
        if name == "llmList" {
            let models = scope
                .wait_result(js.call(&adapter, "listModels", &[first, second]))
                .await?;
            let project = js.function(move |[model, _, _]| model_info(js, &model))?;
            return self.freeze(js.call(&models, "map", &[project])?);
        }
        let model = scope
            .wait_result(js.call(&adapter, "resolveModel", &[first, second, third]))
            .await?;
        model_info(js, &model)
    }

    async fn llm_prepare(&self, scope: Scope<J>, state: J::Value, args: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let [provider, model, signal, context] = args;
        let data = self.llm_call_state(state, [provider, model, signal, context])?;
        let callbacks = js.new_instance("Map", &[])?;
        let prepare = self.method(&data, |driver, data, args| {
            let effect = argument(driver.js, args, 1);
            promise(driver.js, |scope| async move {
                driver.llm_prepare_effect(&scope, &data, (effect, false)).await
            })
        })?;
        js.call(&callbacks, "set", &[js.string("prepare"), prepare])?;
        let plan = js.record(&[("op", js.string("prepare"))])?;
        let host = js.record(&[("callbacks", callbacks)])?;
        let cancel = self.normalized_signal(js.get(&data, "signal")?)?;
        let pending = self.run(plan, host, js.get(&cancel, "signal")?);
        self.await_cancelled(&scope, pending, &cancel).await?;
        let evaluate = self.method(&data, |driver, data, args| {
            let js = driver.js;
            let request = argument(js, args, 0);
            let context = argument(js, args, 1);
            driver.llm_prepared(&data, request, context)
        })?;
        self.freeze(js.record(&[
            ("model", model_info(js, &js.get(&js.get(&data, "prepared")?, "model")?)?),
            ("evaluate", evaluate),
        ])?)
    }

    fn llm_prepared(&self, data: &J::Value, request: J::Value, mut context: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&context) {
            context = js.get(data, "context")?;
        }
        let mut captured = js.get(data, "captured")?;
        self.prepared_target(data, &request, "LLM ")?;
        if js.is_undefined(&captured) {
            captured = self.llm_capture(&js.get(data, "state")?, &request)?;
            js.set(data, "captured", &captured)?;
            js.set(data, "request", &request)?;
        }
        self.llm_stream(data, captured, context)
    }

    fn llm_call_state(&self, state: J::Value, [provider, model, signal, context]: [J::Value; 4]) -> JsResult<J> {
        self.js.record(&[
            ("state", state),
            ("provider", provider),
            ("model", model),
            ("signal", signal),
            ("context", context),
        ])
    }

    async fn llm_evaluate(
        &self,
        scope: Scope<J>,
        state: J::Value,
        (request, context): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let input = self.snapshot_input(request.clone(), js.undefined())?;
        let provider = self.identifier(js.get(&request, "provider")?, "Provider route")?;
        let model = self.identifier(js.get(&request, "model")?, "Model id")?;
        let timeout = self.timeout(
            "LLM decision",
            nullish(js, js.get(&input, "timeoutMs")?, || js.number(NO_DEADLINE)),
            false,
        )?;
        let data = self.llm_call_state(
            state,
            [provider.clone(), model.clone(), js.get(&input, "signal")?, context],
        )?;
        js.set(&data, "input", &input)?;
        js.set(&data, "timeout", &timeout)?;
        js.set(&data, "controller", &js.new_instance("AbortController", &[])?)?;
        let callbacks = js.new_instance("Map", &[])?;
        for name in ["prepare", "evaluate"] {
            let effect = self.method(&data, move |driver, data, args| {
                driver.llm_effect(name, data, argument(driver.js, args, 1))
            })?;
            js.call(&callbacks, "set", &[js.string(name), effect])?;
        }
        let plan = js.record(&[
            ("op", js.string("evaluate")),
            ("llm", js.boolean(true)),
            ("provider", provider),
            ("model", model),
            ("timeoutMs", timeout),
        ])?;
        let host = js.record(&[("callbacks", callbacks)])?;
        let cancel = self.normalized_signal(js.get(&data, "signal")?)?;
        let pending = self.run(plan, host, js.get(&cancel, "signal")?);
        self.await_cancelled(&scope, pending, &cancel).await?;
        js.get(&data, "result")
    }

    fn llm_effect(&self, name: &'static str, data: J::Value, signal: J::Value) -> JsResult<J> {
        let driver = self.clone();
        promise(self.js, |scope| async move {
            if name == "prepare" {
                driver.llm_prepare_effect(&scope, &data, (signal, true)).await
            } else {
                driver.llm_evaluate_effect(&scope, &data, signal).await
            }
        })
    }

    async fn llm_prepare_effect(
        &self,
        scope: &Scope<J>,
        data: &J::Value,
        (effect_signal, direct): (J::Value, bool),
    ) -> JsResult<J> {
        let js = self.js;
        let signal = if direct {
            let controller = js.get(data, "controller")?;
            self.forward_abort(&effect_signal, &controller)?;
            js.get(&controller, "signal")?
        } else {
            nullish(js, js.get(data, "signal")?, || effect_signal)
        };
        let adapter = js.get(&js.get(data, "state")?, "adapter")?;
        let prepared = scope
            .wait_result(js.call(
                &adapter,
                "prepareCall",
                &[
                    js.get(data, "provider")?,
                    js.get(data, "model")?,
                    signal,
                    js.get(data, "context")?,
                ],
            ))
            .await?;
        js.set(data, "prepared", &prepared)?;
        if direct {
            model_info(js, &js.get(&prepared, "model")?)
        } else {
            Ok(js.null())
        }
    }

    async fn llm_evaluate_effect(&self, scope: &Scope<J>, data: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let controller = js.get(data, "controller")?;
        self.forward_abort(&signal, &controller)?;
        let request = self.bind_input(
            js.get(data, "input")?,
            js.record(&[
                ("signal", js.get(&controller, "signal")?),
                ("timeoutMs", js.get(data, "timeout")?),
                ("provider", js.get(data, "provider")?),
                ("model", js.get(data, "model")?),
            ])?,
        )?;
        let captured = self.llm_capture(&js.get(data, "state")?, &request)?;
        let result = scope
            .wait_result(self.llm_stream(data, captured, js.get(data, "context")?))
            .await?;
        js.set(data, "result", &result)?;
        Ok(js.null())
    }

    fn llm_capture(&self, state: &J::Value, request: &J::Value) -> JsResult<J> {
        let js = self.js;
        let input = self.snapshot_input(request.clone(), js.undefined())?;
        let questions = js.get(&input, "questions")?;
        let plan = self.policy(
            "llmPlan",
            js.record(&[
                ("state", js.get(&input, "state")?),
                ("questions", questions.clone()),
                ("provider", js.get(request, "provider")?),
                ("model", js.get(request, "model")?),
                ("config", js.get(state, "config")?),
            ])?,
        )?;
        let generation = js.get(&plan, "generation")?;
        let rubrics = js.get(state, "rubrics")?;
        let mut rubric = js.call(&rubrics, "get", std::slice::from_ref(&questions))?;
        if !js.truthy(&rubric) {
            rubric = js.object()?;
            copy_rubric(js, &generation, &rubric)?;
            self.freeze_json(rubric.clone())?;
            js.call(&rubrics, "set", &[questions, rubric.clone()])?;
        }
        let options = js.object()?;
        js.copy_except(&options, &generation, &RUBRIC)?;
        let message = self.hook("createTextMessage", &[js.get(&plan, "text")?])?;
        js.set(&options, "messages", &js.array(&[message])?)?;
        js.spread(&options, rubric)?;
        js.record(&[("input", input), ("generation", self.freeze_json(options)?)])
    }

    pub(super) fn prepared_target(&self, state: &J::Value, request: &J::Value, label: &str) -> JsResult<J> {
        let js = self.js;
        let prior = js.get(state, "request")?;
        self.policy(
            "preparedTarget",
            js.record(&[
                ("provider", js.get(request, "provider")?),
                ("model", js.get(request, "model")?),
                ("expectedProvider", js.get(state, "provider")?),
                ("expectedModel", js.get(state, "model")?),
                ("label", js.string(label)),
                (
                    "differentRequest",
                    js.boolean(!js.is_undefined(&prior) && !js.equal(&prior, request)),
                ),
            ])?,
        )
    }
}

fn model_info<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let info = js.record(&[
        ("provider", js.get(value, "provider")?),
        ("id", js.get(value, "id")?),
        ("name", js.get(value, "name")?),
    ])?;
    js.call(&js.global_value("Object")?, "freeze", &[info])
}

fn copy_rubric<J: Js>(js: J, generation: &J::Value, rubric: &J::Value) -> JsResult<J, ()> {
    for name in RUBRIC {
        let value = js.get(generation, name)?;
        if !js.is_undefined(&value) {
            js.set(rubric, name, &value)?;
        }
    }
    Ok(())
}
