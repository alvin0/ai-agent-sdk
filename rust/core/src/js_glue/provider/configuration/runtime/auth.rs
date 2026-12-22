use super::{
    Handles, Js, JsResult, Runtime, Type, capture, default_signal, field, fields, freeze, is_array, json, own_data,
    plain, policy, promise,
};

impl<J: Js> Runtime<'_, J> {
    pub(super) fn auth_schemes(&self, value: J::Value, base: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !is_array(js, &value)? {
            return self.auth(&value, base);
        }
        let hooks = self.hooks.clone();
        let base = base.clone();
        let capture = js.function(move |[value, _, _]| Runtime { js, hooks: &hooks }.auth(&value, &base))?;
        js.call(&value, "map", &[capture])
    }

    fn auth(&self, source: &J::Value, base: &J::Value) -> JsResult<J> {
        let js = self.js;
        plain(js, source, "runtime HTTP auth")?;
        let kind = own_data(js, source, js.string("kind"), true)?;
        let mut values = Handles::new(js)?;
        let output = policy((js, self.hooks), "runtimeAuth", &json!(js.text(&kind)), |_, spec| {
            let (key, mode) = field(&spec);
            if mode == "dynamic" {
                return values.put(self.dynamic_auth(source, key, base.clone())?);
            }
            let member = own_data(js, source, js.string(key), mode != "optional")?;
            match mode {
                "credential" => values.put(self.credential(member)?),
                "optional" => values.optional(member),
                _ => values.put(self.identifier(member, 256.0, &format!("auth {mode} name"))?),
            }
        })?;
        let result = js.record(&[("kind", kind)])?;
        js.spread(&result, fields(js, &output, &values)?)?;
        freeze(js, result)
    }

    fn dynamic_auth(&self, source: &J::Value, key: &str, base: J::Value) -> JsResult<J> {
        let js = self.js;
        let resolve = capture(js, source, js.string(key), true)?;
        let signal_default = default_signal(js, self.hooks)?;
        js.function(move |[signal, context, provider]| {
            let resolve = resolve.clone();
            let base = base.clone();
            let signal_default = signal_default.clone();
            let input = dynamic_input(js, [signal, context, provider], [base, signal_default]);
            promise(js, |scope| async move {
                let output = scope
                    .wait_result(js.invoke(&resolve, &js.undefined(), &[input?]))
                    .await?;
                let record = js.object()?;
                js.spread(&record, output)?;
                Ok(record)
            })
        })
    }

    fn credential(&self, source: J::Value) -> JsResult<J> {
        let js = self.js;
        match js.type_of(&source) {
            Type::String => return Ok(source),
            Type::Function => {}
            _ => {
                plain(js, &source, "credential source")?;
            }
        }
        let read = |key| own_data(js, &source, js.string(key), true);
        if !js.equal(&read("kind")?, &js.string("credential-source"))
            || !js.equal(&read("apiVersion")?, &js.get(self.hooks, "credentialVersion")?)
        {
            return Err(self.sdk_error("Credential source is incompatible", "CREDENTIAL_SOURCE_INVALID", None)?);
        }
        let resolve = capture(js, &source, js.string("resolve"), true)?;
        let hooks = self.hooks.clone();
        let no_signal = default_signal(js, &hooks)?;
        js.function(move |[signal, context, _]| {
            let logger = js.opt_get(&context, "logger")?;
            let logger = if js.nullish(&logger) {
                null_logger(js, &hooks)?
            } else {
                logger
            };
            let signal = if js.nullish(&signal) { no_signal.clone() } else { signal };
            js.invoke(
                &resolve,
                &js.undefined(),
                &[js.record(&[("signal", signal), ("logger", logger)])?],
            )
        })
    }
}

fn dynamic_input<J: Js>(
    js: J,
    [signal, context, provider]: [J::Value; 3],
    [base, signal_default]: [J::Value; 2],
) -> JsResult<J> {
    let input = js.record(&[
        (
            "provider",
            if js.is_undefined(&provider) {
                js.string("")
            } else {
                provider
            },
        ),
        ("baseUrl", base),
        ("signal", if js.nullish(&signal) { signal_default } else { signal }),
    ])?;
    if !js.is_undefined(&context) {
        js.define(&input, "context", &context)?;
    }
    Ok(input)
}

fn null_logger<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let mut logger = js.get(hooks, "nullLogger")?;
    if js.is_undefined(&logger) {
        let noop = js.function(move |_| Ok(js.undefined()))?;
        let identity = js.function(move |[value, _, _]| Ok(value))?;
        let candidate = js.object()?;
        js.set(
            &candidate,
            "child",
            &js.bind_private(&identity, &[js.undefined(), candidate.clone()])?,
        )?;
        for key in ["trace", "debug", "info", "warn", "error", "fatal"] {
            js.set(&candidate, key, &noop)?;
        }
        logger = freeze(js, candidate)?;
        js.set(hooks, "nullLogger", &logger)?;
    }
    Ok(logger)
}
