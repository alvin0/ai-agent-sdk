use super::values::{js_value, json_value, policy};
use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    promise::{Deferred, Scope, promise},
};
use crate::provider_http::discovery::{self, Port, Publication, Read};
use serde_json::{Value, json};
use std::slice::from_ref;

pub(super) fn initialize<J: Js>(js: J, options: J::Value) -> JsResult<J> {
    js.record_static(&[("options", options), ("models", js.array(&[])?)])
}

pub(super) fn dispatch<J: Js>(js: J, action: &str, [first, second, _]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    match action {
        "catalogInit" => initialize(js, first),
        "catalogFailed" => Ok(js.boolean(!js.is_undefined(&js.get_static(&first, "failedAt")?))),
        "catalogResolve" => promise(js, move |scope| resolve(js, scope, [first, second, hooks])),
        _ => Err(js.error("TypeError", "Unknown provider catalog operation")),
    }
}

async fn resolve<J: Js>(js: J, scope: Scope<J>, [catalog, args, hooks]: [J::Value; 3]) -> JsResult<J> {
    let invocation = js.get_static(&args, "3")?;
    let signal = js.get_static(&invocation, "signal")?;
    let state = js.record_static(&[
        ("catalog", catalog),
        ("hooks", hooks),
        ("provider", js.get_static(&args, "0")?),
        ("baseUrl", js.get_static(&args, "1")?),
        ("headers", js.get_static(&args, "2")?),
        ("signal", signal),
        ("context", js.get_static(&invocation, "context")?),
    ])?;
    let signal = js.get_object_static(&state, "signal")?;
    let result = discovery::resolve(Binding {
        js,
        scope: &scope,
        state: &state,
        signal,
    })
    .await;
    release(js, &state)?;
    result
}

struct Binding<'a, J: Js> {
    js: J,
    scope: &'a Scope<J>,
    state: &'a J::Value,
    signal: J::Value,
}

impl<J: Js> Port for Binding<'_, J> {
    type Models = J::Value;
    type Error = J::Error;
    type Wait = J::Value;
    type Lease = J::Value;

    async fn admit(&self) -> JsResult<J, Read<J::Value, J::Value, J::Value>> {
        let js = self.js;
        let action = admit(js, self.state)?;
        match js.text(&action).as_deref() {
            Some("ready") => js.get_object_static(self.state, "result").map(Read::Ready),
            Some("follow") => js.get_object_static(self.state, "shared").map(Read::Follow),
            Some("lead") => js.get_object_static(self.state, "pending").map(Read::Lead),
            _ => Err(js.error("TypeError", "Invalid HTTP catalog admission")),
        }
    }

    async fn follow(&self, shared: J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let wait = if js.is_undefined(&self.signal) {
            shared
        } else {
            super::http_boundary::race(js, shared, self.signal.clone())?
        };
        let result = self.scope.wait_result(Ok(wait)).await?;
        Ok((!js.is_undefined(&result)).then_some(result))
    }

    async fn load(&self, pending: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let settled = self.scope.wait_result(Ok(pending.clone())).await;
        let signal = &self.signal;
        if !js.is_undefined(signal) && js.truthy(&js.get_static(signal, "aborted")?) {
            if let Err(error) = settled {
                js.caught(error)?;
            }
            return Err(js.throw(super::http_boundary::reason(js, signal)?));
        }
        match settled {
            Ok(models) => Ok(Some(models)),
            Err(error) => {
                js.caught(error)?;
                Ok(None)
            }
        }
    }

    async fn publish(&self, _: J::Value, outcome: Publication<J::Value>) -> JsResult<J> {
        let js = self.js;
        if let Publication::Found(models) = &outcome {
            js.set_static(self.state, "discovered", models)?;
        }
        finish(js, self.state, js.string(outcome.name()))?;
        js.get_object_static(self.state, "result")
    }
}

fn facts<J: Js>(js: J, catalog: &J::Value) -> JsResult<J, Value> {
    let options = js.get_static(catalog, "options")?;
    let facts = js.record_static(&[
        (
            "enabled",
            js.boolean(!js.is_undefined(&js.get_static(&options, "discoverModels")?)),
        ),
        (
            "inflight",
            js.boolean(!js.is_undefined(&js.get_static(catalog, "flight")?)),
        ),
        ("now", js.call(&js.global_value("Date")?, "now", &[])?),
        ("fetchedAt", js.get_static(catalog, "fetchedAt")?),
        ("failedAt", js.get_static(catalog, "failedAt")?),
    ])?;
    for (field, output) in [
        ("catalogTtlMs", "ttl"),
        ("catalogStaleTtlMs", "staleTtl"),
        ("catalogFailureBackoffMs", "backoff"),
    ] {
        js.define(&facts, output, &js.get(&options, field)?)?;
    }
    json_value(js, facts)
}

fn admit<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let hooks = js.get_object_static(state, "hooks")?;
    let catalog = js.get_object_static(state, "catalog")?;
    let action = policy((js, &hooks), "catalogAdmit", &facts(js, &catalog)?, |action, _| {
        match action {
            "cached" => js.set_static(state, "result", &js.get_static(&catalog, "models")?)?,
            "empty" => js.set_static(state, "result", &js.array(&[])?)?,
            "follow" => js.set_static(state, "shared", &js.get_static(&catalog, "flight")?)?,
            "lead" => lead(js, state, &catalog)?,
            _ => return Err(js.error("TypeError", "Unknown catalog admission effect")),
        }
        Ok(Value::Null)
    })?;
    js_value(js, &action)
}

fn lead<J: Js>(js: J, state: &J::Value, catalog: &J::Value) -> JsResult<J, ()> {
    let slot = Deferred::new(js)?;
    js.set_static(catalog, "flight", &slot.promise)?;
    js.set_static(state, "own", &slot.promise)?;
    js.set_static(state, "release", &slot.resolve)?;
    let captured = state.clone();
    let pending = promise(js, move |scope| load(js, scope, captured))?;
    js.set_static(state, "pending", &pending)?;
    Ok(())
}

async fn load<J: Js>(js: J, scope: Scope<J>, state: J::Value) -> JsResult<J> {
    let catalog = js.get_object_static(&state, "catalog")?;
    let options = js.get_static(&catalog, "options")?;
    let hooks = js.get_object_static(&state, "hooks")?;
    let base = js.get_object_static(&state, "baseUrl")?;
    let provider = js.get_object_static(&state, "provider")?;
    let origin = js.get(&js.new_instance("URL", &[base])?, "origin")?;
    let context = js.get_object_static(&state, "context")?;
    let pending = if js.nullish(&context) {
        discover(js, &state)
    } else {
        let invoke = callback_with(js, &state, |js, state, _| discover(js, &state))?;
        js.call_static(
            &hooks,
            "observeModelCatalogOperation",
            &[context, provider, origin, invoke],
        )
    };
    let found = scope.wait_result(pending).await?;
    let count = bound(js, &hooks, &options, ("maxCatalogModels", "DEFAULT_MAX_CATALOG_MODELS"))?;
    let bytes = bound(js, &hooks, &options, ("maxCatalogBytes", "DEFAULT_MAX_CATALOG_BYTES"))?;
    let facts = json!([null, js.numeric(&count), js.numeric(&bytes), true]);
    policy((js, &hooks), "boundedCatalog", &facts, |kind, _| {
        let number = match kind {
            "length" if super::values::is_array(js, &found)? => js.get_static(&found, "length")?,
            "length" => return Ok(Value::Null),
            "bytes" => super::http_surface::catalog_bytes(js, found.clone())?,
            _ => return Err(js.error("TypeError", "Unexpected catalog validation effect")),
        };
        Ok(json!(js.numeric(&number)))
    })?;
    js.call_static(&hooks, "detachedFrozen", &[found])
}

fn discover<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let args = js.object()?;
    for key in ["baseUrl", "headers", "provider", "signal", "context"] {
        let value = js.get(state, key)?;
        if !matches!(key, "signal" | "context") || !js.is_undefined(&value) {
            js.set(&args, key, &value)?;
        }
    }
    let options = js.get(&js.get_object_static(state, "catalog")?, "options")?;
    let pending = js.call_static(&options, "discoverModels", &[args])?;
    let signal = js.get_object_static(state, "signal")?;
    if js.is_undefined(&signal) {
        Ok(pending)
    } else {
        super::http_boundary::race(js, pending, signal)
    }
}

fn bound<J: Js>(js: J, hooks: &J::Value, options: &J::Value, (key, default): (&str, &str)) -> JsResult<J> {
    let value = js.get(options, key)?;
    if js.nullish(&value) {
        js.get(hooks, default)
    } else {
        Ok(value)
    }
}

fn finish<J: Js>(js: J, state: &J::Value, outcome: J::Value) -> JsResult<J> {
    let hooks = js.get_object_static(state, "hooks")?;
    let catalog = js.get_object_static(state, "catalog")?;
    let input = json!([json_value(js, outcome)?, facts(js, &catalog)?]);
    let result = policy((js, &hooks), "catalogFinish", &input, |action, value| {
        match action {
            "publish" => {
                let models = js.get_object_static(state, "discovered")?;
                js.set_static(state, "result", &models)?;
                js.set_static(&catalog, "models", &models)?;
                js.set_static(&catalog, "fetchedAt", &js_value(js, &value)?)?;
                js.set_static(&catalog, "failedAt", &js.undefined())?;
            }
            "fail" => js.set_static(&catalog, "failedAt", &js_value(js, &value)?)?,
            "cached" => js.set_static(state, "result", &js.get_static(&catalog, "models")?)?,
            "empty" => js.set_static(state, "result", &js.array(&[])?)?,
            _ => return Err(js.error("TypeError", "Unknown catalog completion effect")),
        }
        Ok(Value::Null)
    })?;
    js_value(js, &result)
}

fn release<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let own = js.get_object_static(state, "own")?;
    if js.is_undefined(&own) {
        return Ok(());
    }
    let catalog = js.get_object_static(state, "catalog")?;
    if js.equal(&own, &js.get_static(&catalog, "flight")?) {
        js.set_static(&catalog, "flight", &js.undefined())?;
    }
    let result = js.get_object_static(state, "result")?;
    js.invoke(
        &js.get_object_static(state, "release")?,
        &js.undefined(),
        from_ref(&result),
    )?;
    Ok(())
}
