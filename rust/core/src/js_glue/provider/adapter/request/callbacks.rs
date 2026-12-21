use super::bind_shared;
use super::{Js, JsResult, Request, build_body};
impl<J: Js> Request<J> {
    pub(super) fn error_code(&self) -> JsResult<J> {
        let js = self.adapter.js;
        if !js.is_undefined(&self.adapter_member("errorCode")?) {
            return self
                .adapter
                .configured("configuredClassifier", &self.adapter_member("errorCode")?, &[]);
        }
        if js.equal(
            &js.get_static(&self.adapter.receiver, "providerErrorCode")?,
            &js.get_static(&self.adapter.base, "providerErrorCode")?,
        ) {
            return Ok(js.undefined());
        }
        bind_shared(
            js,
            "providerCode",
            &self.adapter.receiver,
            |js, [receiver, status, detail]| js.call_static(&receiver, "providerErrorCode", &[status, detail]),
        )
    }

    pub(super) fn install_translator(&mut self) -> JsResult<J, ()> {
        let js = self.adapter.js;
        let adapter = self.adapter.clone();
        let request = self.request.clone();
        let translate = js.function(move |[events, _, _]| adapter.invoke("translate", &[events, request.clone()]))?;
        let translator = js.construct(&js.get_static(&self.adapter.host, "translator")?, &[translate])?;
        let pull = bind_shared(js, "pullTranslator", &translator, |js, [translator, value, _]| {
            js.call_static(&translator, "pull", &[value])
        })?;
        js.call_static(&self.callbacks()?, "set", &[js.string("translate"), pull])?;
        self.translator = translator;
        Ok(())
    }

    pub(super) fn callback_config(&self, [display, provider, model]: [J::Value; 3], logging: bool) -> JsResult<J> {
        let js = self.adapter.js;
        let config = js.record_static(&[
            ("connection", self.connection.clone()),
            ("displayName", display),
            ("provider", provider),
            ("model", model),
            ("accept", js.string("text/event-stream")),
        ])?;
        self.install_body(&config, logging)?;
        Ok(config)
    }
    pub(super) fn attach_request_logger(&self, config: &J::Value, enabled: bool) -> JsResult<J, ()> {
        let js = self.adapter.js;
        let observer = if enabled {
            bind_shared(js, "requestLog", &self.adapter.receiver, |js, [receiver, record, _]| {
                js.call_static(&receiver, "observeRequest", &[record])
            })?
        } else {
            js.undefined()
        };
        js.set_static(config, "observeRequest", &observer)
    }

    pub(super) fn install_body(&self, config: &J::Value, log_request: bool) -> JsResult<J, ()> {
        let js = self.adapter.js;
        let adapter = self.adapter.clone();
        let request = self.request.clone();
        let path = js.function(move |_| adapter.path(&request))?;
        let descriptor = js.record_static(&[
            ("get", path),
            ("enumerable", js.boolean(true)),
            ("configurable", js.boolean(true)),
        ])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[config.clone(), js.string("path"), descriptor],
        )?;
        let body = self.body.clone();
        let adapter = self.adapter.clone();
        let request = self.request.clone();
        let build = js.function(move |[signal, _, _]| build_body(&adapter, &request, &body, (signal, log_request)))?;
        js.set_static(config, "body", &build)?;
        if !js.is_undefined(&self.body) {
            self.attach_prepared(config)?;
        }
        Ok(())
    }

    pub(super) fn attach_prepared(&self, config: &J::Value) -> JsResult<J, ()> {
        let js = self.adapter.js;
        let read = bind_shared(js, "readBody", &self.body, |js, [body, _, _]| {
            js.get_static(&body, "value")
        })?;
        let release = bind_shared(js, "releaseBody", &self.body, |js, [body, _, _]| {
            js.call(
                &js.global_value("Reflect")?,
                "deleteProperty",
                &[body, js.string("prepared")],
            )?;
            Ok(js.undefined())
        })?;
        js.set_static(config, "loggedBody", &read)?;
        js.set_static(config, "releaseSerializedBody", &release)
    }
}

impl<J: Js> super::Build<J> {
    pub(in crate::js_glue::provider) fn dual(&self) -> JsResult<J, bool> {
        self.adapter
            .configured
            .get()
            .map_or(Ok(false), |config| config.dual(self.adapter.js))
    }
}
