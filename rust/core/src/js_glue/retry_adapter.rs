use super::{Js, JsResult, delegate, model_metadata, promise};
use std::rc::Rc;

// The private hook table is per module. Only the JS handle is bound per
// adapter. Detached methods retain their owner without a native root cycle.
const METHODS: [&str; 6] = [
    "providerInfo",
    "providerRetryPolicy",
    "listModels",
    "resolveModel",
    "prepareCall",
    "stream",
];

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let hooks = js.get_static(args, "2")?;
    let adapter = js.construct(&js.get_static(&hooks, "RetryingAdapter")?, &[])?;
    let methods = template(js, &hooks)?;
    let object = js.global_value("Object")?;
    for name in METHODS {
        let method = js.get_static(&methods, name)?;
        let bound = js.call_static(&method, "bind", &[js.undefined(), args.clone()])?;
        let descriptor = js.record_static(&[
            ("value", bound),
            ("writable", js.boolean(true)),
            ("configurable", js.boolean(true)),
        ])?;
        js.call_static(
            &object,
            "defineProperty",
            &[adapter.clone(), js.string(name), descriptor],
        )?;
    }
    Ok(adapter)
}

fn template<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let methods = crate::js_glue::callback::slot(js, hooks, "retryMethods")?;
    if !js.is_undefined(&methods) {
        return Ok(methods);
    }

    let methods = js.object()?;
    for name in METHODS {
        let forward = js.function5(move |[owner, a, b, c, d]| {
            let retry = Rc::new(Retry::load(js, &owner)?);
            match name {
                "prepareCall" => retry.prepare([a, b, c, d]),
                "stream" => {
                    let policy = retry.policy(js.get_static(&a, "provider")?)?;
                    let inner = retry.inner.clone();
                    retry.open(a, b, (policy, inner))
                }
                "resolveModel" => js.call_static(&retry.inner, name, &[a, b, c]),
                _ => js.call_static(&retry.inner, name, &[a]),
            }
        })?;
        js.set_static(&methods, name, &forward)?;
    }
    js.set_static(hooks, "retryMethods", &methods)?;
    Ok(methods)
}

pub(super) struct Retry<J: Js> {
    js: J,
    inner: J::Value,
    options: J::Value,
    hooks: J::Value,
}

impl<J: Js> Retry<J> {
    fn load(js: J, state: &J::Value) -> JsResult<J, Self> {
        Ok(Self {
            js,
            inner: js.get_static(state, "0")?,
            options: js.get_static(state, "1")?,
            hooks: js.get_static(state, "2")?,
        })
    }

    fn prepare(self: Rc<Self>, arguments: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        promise::promise(js, move |scope| async move {
            let result = js.call_static(&self.inner, "prepareCall", &arguments);
            let prepared = scope.wait_result(result).await?;
            let [provider, _, _, context] = arguments;
            let policy = self.policy(provider)?;
            let model = js.get_static(&prepared, "model")?;
            let stream = self.prepared_stream(prepared, context, policy)?;
            js.record(&[("model", model), ("stream", stream)])
        })
    }

    fn prepared_stream(self: Rc<Self>, prepared: J::Value, context: J::Value, policy: J::Value) -> JsResult<J> {
        let js = self.js;
        js.function(move |[request, invocation, _]| {
            let invocation = if js.is_undefined(&invocation) {
                context.clone()
            } else {
                invocation
            };
            Rc::clone(&self).open(request, invocation, (policy.clone(), prepared.clone()))
        })
    }

    fn policy(&self, provider: J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = js.get_static(&self.options, "policy")?;
        let configured = if js.is_undefined(&policy) {
            let adapter = js.call_static(&self.inner, "providerRetryPolicy", std::slice::from_ref(&provider))?;
            if !js.nullish(&adapter) {
                return Ok(adapter);
            }
            js.undefined()
        } else {
            js.get_static(&self.options, "policy")?
        };
        let method = js.get_static(&self.hooks, "resolveRetryPolicy")?;
        let label = js.call_static(
            &js.string("withRetry(\""),
            "concat",
            &[provider, js.string("\").policy")],
        )?;
        js.invoke(&method, &js.undefined(), &[configured, label])
    }

    fn open(self: Rc<Self>, request: J::Value, context: J::Value, dispatch: (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        delegate::observed_producer(js, &self.hooks.clone(), move |_| {
            Box::pin(async move { self.start(request, context, dispatch).map(delegate::Opened::Producer) })
        })
    }

    fn start(
        self: Rc<Self>,
        request: J::Value,
        context: J::Value,
        dispatch: (J::Value, J::Value),
    ) -> JsResult<J, Rc<dyn delegate::Producer<J>>> {
        let js = self.js;
        let (policy, target) = dispatch;
        let random = js.get_static(&self.options, "random")?;
        let random = if js.nullish(&random) {
            js.get_static(&js.global_value("Math")?, "random")?
        } else {
            random
        };
        let plan = self.plan(&request, &policy)?;
        let teardown = js.get_static(&self.options, "teardownTimeoutMs")?;
        let stream = js.get_static(&self.hooks, "modelAttemptStream")?;
        // Ask the selected runtime for its timer and error capabilities.
        // Keep the producer, dispatch target and observer in this frame.
        let hooks = js.invoke(&stream, &js.undefined(), &[])?;
        let retry = super::attempt_stream::RetryDispatch {
            owner: self,
            request,
            context,
            target,
            random,
            policy,
        };
        super::attempt_stream::retry(js, hooks, [plan, teardown], retry)
    }

    fn plan(&self, request: &J::Value, policy: &J::Value) -> JsResult<J> {
        let js = self.js;
        let always = js.equal(&js.get_static(policy, "mode")?, &js.string("always"));
        let cap = if always && js.is_undefined(&js.get_static(request, "signal")?) {
            0.0
        } else {
            self.buffer_cap()?
        };
        let always = js.equal(&js.get_static(policy, "mode")?, &js.string("always"));
        let has_signal = !js.is_undefined(&js.get_static(request, "signal")?);
        let normal = js.string("normal");
        let retries = if js.equal(&js.get_static(policy, "mode")?, &normal) {
            js.get_static(policy, "maxRetries")?
        } else {
            js.number(0.0)
        };
        let retryable = if js.equal(&js.get_static(policy, "mode")?, &normal) {
            js.get_static(policy, "retryableCodes")?
        } else {
            js.array(&[])?
        };
        js.record(&[
            ("kind", js.string("retry")),
            ("always", js.boolean(always)),
            ("hasSignal", js.boolean(has_signal)),
            ("cap", js.number(cap)),
            ("maxRetries", retries),
            ("retryableCodes", retryable),
            ("initialDelayMs", js.get_static(policy, "initialDelayMs")?),
            ("maxDelayMs", js.get_static(policy, "maxDelayMs")?),
            ("jitterRatio", js.get_static(policy, "jitterRatio")?),
        ])
    }

    fn buffer_cap(&self) -> JsResult<J, f64> {
        let js = self.js;
        let option = js.get_static(&self.options, "bufferReasoningPrefix")?;
        if js.is_undefined(&option) || js.equal(&option, &js.boolean(false)) {
            return Ok(0.0);
        }
        if js.equal(&option, &js.boolean(true)) {
            return Ok(4096.0);
        }
        let max = js.get_static(&option, "maxChunks")?;
        let number = js.global_value("Number")?;
        if js.truthy(&js.call_static(&number, "isSafeInteger", &[max])?) {
            let bound = model_metadata::number(js, js.get_static(&option, "maxChunks")?)?;
            if bound.partial_cmp(&1.0) != Some(std::cmp::Ordering::Less) {
                let cap = js.get_static(&option, "maxChunks")?;
                return model_metadata::number(js, cap);
            }
        }
        Err(js.error(
            "RangeError",
            "bufferReasoningPrefix.maxChunks must be a positive safe integer",
        ))
    }

    pub(super) fn observe(
        &self,
        (request, context): (&J::Value, &J::Value),
        policy: &J::Value,
        value: &J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let attempt = js.get_static(value, "attempt")?;
        let failure = js.get_static(value, "failure")?;
        let delay = js.get_static(value, "delayMs")?;
        let delay = if js.nullish(&delay) { js.number(f64::NAN) } else { delay };
        let record = js.opt_get_static(context, "recordProviderRetry")?;
        if !js.nullish(&record) {
            let payload = js.record(&[
                (
                    "nextAttemptNumber",
                    js.number(model_metadata::number(js, attempt.clone())? + 1.0),
                ),
                ("delayMs", delay.clone()),
                ("failureCode", js.get_static(&failure, "code")?),
            ])?;
            js.invoke(&record, context, &[payload])?;
        }
        let result = self.notify_observer(request, policy, [attempt, delay, failure]);
        if let Err(error) = result {
            js.caught(error)?;
        }
        Ok(js.undefined())
    }

    fn notify_observer(&self, request: &J::Value, policy: &J::Value, values: [J::Value; 3]) -> JsResult<J, ()> {
        let js = self.js;
        let observer = js.get_static(&self.options, "onRetry")?;
        if js.nullish(&observer) {
            return Ok(());
        }
        let [attempt, delay, failure] = values;
        let provider = js.get_static(request, "provider")?;
        let max_retries = if js.equal(&js.get_static(policy, "mode")?, &js.string("normal")) {
            js.get_static(policy, "maxRetries")?
        } else {
            js.undefined()
        };
        let payload = js.record(&[
            ("provider", provider),
            ("attempt", attempt),
            ("maxRetries", max_retries),
            ("failure", failure),
            ("delayMs", delay),
        ])?;
        js.invoke(&observer, &self.options, &[payload])?;
        Ok(())
    }
}
