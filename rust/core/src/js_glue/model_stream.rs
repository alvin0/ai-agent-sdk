use super::{Js, JsResult, delegate, promise};
use crate::runtime::adapter_failure_kind;
use std::{cell::RefCell, rc::Rc};

pub(super) fn open<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    delegate::observed_producer(js, &hooks.clone(), move |scope| {
        Box::pin(async move {
            let cursor = ModelStream {
                js,
                options: js.get_static(&input, "options")?,
                context: js.get_static(&input, "context")?,
                prepared: js.get_static(&input, "prepared")?,
                lookup: js.get_static(&input, "registeredAdapter")?,
                tasks: hooks.clone(),
                input,
                hooks,
                dispatched: None,
            }
            .start(scope)
            .await?;
            Ok(delegate::Opened::Producer(Rc::new(cursor)))
        })
    })
}

impl<J: Js> ModelStream<J> {
    pub(super) async fn start(self, scope: &promise::Scope<J>) -> JsResult<J, Cursor<J>> {
        let js = self.js;
        let (iterator, failure, signal) = match self.prepare(scope).await {
            Ok(iterator) => (Some(iterator), None, self.signal()?),
            Err(error) => {
                let error = js.caught(error)?;
                let signal = self.signal()?;
                let failure = self.failure(error, signal.clone())?;
                (None, Some(failure), signal)
            }
        };
        Ok(Cursor {
            signal,
            stream: self,
            iterator: RefCell::new(iterator),
            failure: RefCell::new(failure),
        })
    }
}

pub(super) struct ModelStream<J: Js> {
    pub(super) dispatched: Option<Rc<std::cell::Cell<bool>>>,
    pub(super) js: J,
    pub(super) input: J::Value,
    pub(super) hooks: J::Value,
    pub(super) tasks: J::Value,
    pub(super) options: J::Value,
    pub(super) context: J::Value,
    pub(super) prepared: J::Value,
    pub(super) lookup: J::Value,
}

impl<J: Js> ModelStream<J> {
    fn hook(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get_static(&self.hooks, name)?, &js.undefined(), args)
    }

    fn signal(&self) -> JsResult<J> {
        self.js.get_static(&self.options, "signal")
    }

    fn check_signal(&self) -> JsResult<J, ()> {
        let js = self.js;
        let signal = self.signal()?;
        if !js.nullish(&signal) {
            js.call_static(&signal, "throwIfAborted", &[])?;
        }
        Ok(())
    }

    async fn prepare(&self, scope: &promise::Scope<J>) -> JsResult<J> {
        let js = self.js;
        self.check_signal()?;
        let prepared = self.prepared.clone();
        let registration = js.opt_get_static(&prepared, "registration")?;
        let registration = if js.nullish(&registration) {
            let routes = if self.dispatched.is_some() {
                js.get_static(&self.input, "routes")?
            } else {
                self.input.clone()
            };
            js.call_static(&routes, "registration", &[js.get_static(&self.options, "provider")?])?
        } else {
            registration
        };
        let adapter = js.get_static(&registration, "adapter")?;
        let dispatch = self.dispatch(scope, prepared, (&adapter, &registration)).await?;
        let options = self.merge_config(dispatch.config)?;
        // The compaction replay has already removed unsupported modalities
        // and provider-specific state. Check identity after middleware.
        let sanitized = self.summary_replay(&options)?;
        let projected = if sanitized
            && js.is_undefined(&js.get_static(&options, "imagePolicy")?)
            && js.is_undefined(&js.get_static(&options, "documentPolicy")?)
        {
            options
        } else {
            self.hook("projectCallInput", &[options, dispatch.model.clone()])?
        };
        self.validate_tools(&projected, &dispatch.model)?;
        self.check_signal()?;
        if let Some(sent) = &self.dispatched {
            sent.set(true);
        } else {
            js.call_static(&self.input, "onDispatch", &[])?;
        }
        let replay = if sanitized {
            projected
        } else {
            self.hook("projectReplayForAdapter", &[projected, adapter, self.lookup.clone()])?
        };
        let source = js.call_static(&dispatch.receiver, dispatch.method, &[replay, self.context.clone()])?;
        let symbol = js.iterator_key(true)?;
        let method = js.call_static(&js.global_value("Reflect")?, "get", &[source.clone(), symbol])?;
        js.invoke(&method, &source, &[])
            .or_else(|error| js.member_failure(&method, "o.dispatch(...)[Symbol.asyncIterator]", error))
    }

    fn summary_replay(&self, options: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        // Never probe messages on an unrelated user call. Only the exact
        // prepared request can carry the proof, and its array must still match.
        if js.nullish(&self.prepared) {
            return Ok(false);
        }
        let lookup = js.get_static(&self.hooks, "summaryReplayFor")?;
        if js.is_undefined(&lookup) {
            return Ok(false);
        }
        let original = js.invoke(&lookup, &js.undefined(), std::slice::from_ref(&self.options))?;
        Ok(!js.is_undefined(&original) && js.equal(&original, &js.get_static(options, "messages")?))
    }

    async fn dispatch(
        &self,
        scope: &promise::Scope<J>,
        prepared: J::Value,
        (adapter, registration): (&J::Value, &J::Value),
    ) -> JsResult<J, Dispatch<J>> {
        let js = self.js;
        if !js.is_undefined(&prepared) {
            return self.prepared_dispatch(&prepared);
        }
        let options = &self.options;
        let prepare = js.call_static(
            adapter,
            "prepareCall",
            &[
                js.get_static(options, "provider")?,
                js.get_static(options, "model")?,
                self.signal()?,
                self.context.clone(),
            ],
        );
        let receiver = scope.wait_result(prepare).await?;
        let model = self.hook(
            "normalizeResolvedModelInfo",
            &[
                js.get_static(&js.get_static(registration, "provider")?, "id")?,
                js.get_static(options, "model")?,
                js.get_static(&receiver, "model")?,
                js.record(&[
                    ("maxBytes", js.get_static(&self.input, "maxCatalogBytes")?),
                    ("defaults", js.get_static(&self.input, "defaults")?),
                ])?,
            ],
        )?;
        let resolved = self.hook(
            "resolveCallWithModelInfo",
            &[options.clone(), model.clone(), js.get_static(&self.input, "defaults")?],
        )?;
        let config = js.get_static(&resolved, "config")?;
        Ok(Dispatch {
            model,
            config,
            method: "stream",
            receiver,
        })
    }

    fn prepared_dispatch(&self, prepared: &J::Value) -> JsResult<J, Dispatch<J>> {
        let js = self.js;
        let config = js.get_static(prepared, "config")?;
        if !self.config_equals(config)? {
            return Err(self.error(
                "prepared call config changed before adapter dispatch",
                "INVALID_PREPARED_CALL",
            )?);
        }
        let model = js.get_static(prepared, "modelInfo")?;
        let config = js.get_static(prepared, "config")?;
        let method = js.get_static(prepared, "dispatch")?;
        let receiver = js.record(&[
            ("modelInfo", model.clone()),
            ("config", config.clone()),
            ("dispatch", method),
        ])?;
        Ok(Dispatch {
            model,
            config,
            method: "dispatch",
            receiver,
        })
    }

    fn merge_config(&self, config: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.config_equals(config.clone())? {
            return Ok(self.options.clone());
        }
        let merged = js.object()?;
        js.spread(&merged, self.options.clone())?;
        js.spread(&merged, config)?;
        Ok(merged)
    }

    fn config_equals(&self, config: J::Value) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.hook("callConfigEquals", &[self.options.clone(), config])?))
    }

    fn validate_tools(&self, options: &J::Value, model: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&js.get_static(model, "nativeTools")?) {
            let tools = js.get_static(options, "tools")?;
            if !js.nullish(&tools) {
                return super::iterable::for_each(js, &tools, |tool| self.validate_tool(&tool, model));
            }
        }
        Ok(())
    }

    fn validate_tool(&self, tool: &J::Value, model: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.truthy(&self.hook("isNativeToolSchema", std::slice::from_ref(tool))?) {
            return Ok(());
        }
        let supported = js.get_static(model, "nativeTools")?;
        if js.truthy(&js.call_static(&supported, "includes", &[js.get_static(tool, "name")?])?) {
            return Ok(());
        }
        let message = js.call_static(
            &js.string("model \""),
            "concat",
            &[
                js.get_static(model, "id")?,
                js.string("\" on route \""),
                js.get_static(model, "provider")?,
                js.string("\" does not support native tool \""),
                js.get_static(tool, "name")?,
                js.string("\""),
            ],
        )?;
        Err(self.model_error(message, "UNSUPPORTED_NATIVE_TOOL")?)
    }

    fn error(&self, message: &str, code: &str) -> JsResult<J, J::Error> {
        self.model_error(self.js.string(message), code)
    }

    fn model_error(&self, message: J::Value, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        Ok(js.throw(js.construct(&js.get_static(&self.hooks, "ModelError")?, &[message, js.string(code)])?))
    }

    fn failure(&self, error: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let failure = self.hook("normalizeModelFailure", &[error])?;
        let aborted = js.equal(&js.opt_get_static(&signal, "aborted")?, &js.boolean(true));
        let code = js.text(&js.get_static(&failure, "code")?).unwrap_or_default();
        let reason = js.record(&[
            ("kind", js.string(adapter_failure_kind(aborted, &code))),
            ("failure", failure),
        ])?;
        js.record(&[("type", js.string("finish")), ("reason", reason)])
    }
}

struct Dispatch<J: Js> {
    model: J::Value,
    config: J::Value,
    receiver: J::Value,
    method: &'static str,
}

pub(super) struct Cursor<J: Js> {
    failure: RefCell<Option<J::Value>>,
    stream: ModelStream<J>,
    signal: J::Value,
    pub(super) iterator: RefCell<Option<J::Value>>,
}

impl<J: Js> delegate::Producer<J> for Cursor<J> {
    fn step<'a>(
        &'a self,
        scope: &'a promise::Scope<J>,
        action: delegate::Action,
        input: J::Value,
    ) -> delegate::FutureResult<'a, J> {
        let js = self.stream.js;
        Box::pin(async move {
            match action {
                delegate::Action::Next => match self.next(scope).await? {
                    Some(value) => item(js, value, false),
                    None => item(js, js.undefined(), true),
                },
                delegate::Action::Return => {
                    self.close(scope).await?;
                    item(js, scope.wait_result(Ok(input)).await?, true)
                }
                delegate::Action::Throw => {
                    self.close(scope).await?;
                    Err(js.throw(input))
                }
            }
        })
    }
}

impl<J: Js> Cursor<J> {
    pub(super) async fn next(&self, scope: &promise::Scope<J>) -> JsResult<J, Option<J::Value>> {
        let Some(iterator) = self.iterator.borrow().clone() else {
            return Ok(self.failure.take());
        };
        let pending = self.stream.hook("readAdapterItem", &[iterator]);
        match scope.wait_result(pending).await {
            Ok(next) => self.accept(&next),
            Err(error) => {
                self.close(scope).await?;
                Err(error)
            }
        }
    }

    pub(super) fn accept(&self, next: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.stream.js;
        if js.truthy(&js.get_static(next, "done")?) {
            self.iterator.take();
            return Ok(None);
        }
        let value = js.get_static(next, "value")?;
        if js.truthy(&js.get_static(next, "failed")?) {
            self.iterator.take();
            return self.stream.failure(value, self.signal.clone()).map(Some);
        }
        Ok(Some(value))
    }

    pub(super) async fn close(&self, scope: &promise::Scope<J>) -> JsResult<J, ()> {
        let js = self.stream.js;
        let Some(iterator) = self.iterator.take() else {
            return Ok(());
        };
        let close = js.get_static(&iterator, "return")?;
        if js.nullish(&close) {
            return Ok(());
        }
        let close = js.function(move |_| {
            let result = js.invoke(&close, &iterator, &[]);
            promise::promise(js, |scope| async move {
                scope.wait_result(result).await?;
                Ok(js.null())
            })
        })?;
        let callbacks = js.new_instance("Map", &[])?;
        js.call_static(&callbacks, "set", &[js.string("close"), close])?;
        let host = self
            .stream
            .hook("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let task = js.invoke(
            &js.get_static(&self.stream.tasks, "modelStreamTask")?,
            &js.undefined(),
            &[js.string(r#"{"kind":"closeAdapter"}"#)],
        )?;
        let result = scope
            .wait_result(self.stream.hook("runRustTask", &[task, host]))
            .await?;
        if !js.truthy(&result) {
            return Err(self.stream.error(
                "model adapter ignored cancellation for more than 30000ms",
                "MODEL_TEARDOWN_TIMEOUT",
            )?);
        }
        Ok(())
    }
}

fn item<J: Js>(js: J, value: J::Value, done: bool) -> JsResult<J> {
    js.record(&[("value", value), ("done", js.boolean(done))])
}
