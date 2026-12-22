mod batch;
mod messages;
mod project;
mod retention;
mod width;

use super::{Js, JsResult, Type, callback::callback_with};

#[derive(Clone)]
struct Images<J: Js> {
    js: J,
    api: J::Value,
    policy: J::Value,
}

/// `historyImagesFactory` builds the history image host; `imageRetention` resolves session options.
pub(super) fn glue<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    if method == "imageRetention" {
        return super::image_retention_options::dispatch(js, args);
    }
    factory(js, js.get(args, "0")?)
}

fn factory<J: Js>(js: J, api: J::Value) -> JsResult<J> {
    // TypeScript request projections share this placeholder cache.
    if js.is_undefined(&js.get(&api, "caches")?) {
        js.set(&api, "caches", &js.new_instance("WeakMap", &[])?)?;
    }
    js.set_static(
        &api,
        "safeData",
        &js.new_instance("RegExp", &[js.string("^[A-Za-z0-9+/=_-]*$")])?,
    )?;
    js.set_static(&api, "visit", &js.entry("image-count-child", batch::child)?)?;
    callback_with(js, &api, dispatch)
}

fn dispatch<J: Js>(js: J, api: J::Value, args: &[J::Value]) -> JsResult<J> {
    let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
    let name = js.text(&arg(0)).unwrap_or_default();
    let host = Images {
        js,
        api,
        policy: if name == "project" { arg(3) } else { arg(2) },
    };
    match name.as_str() {
        "event" => host.event(arg(1), arg(3)),
        "preLimits" => retention::pre_limits(js, &arg(1)),
        "pruneSnapshot" => host.prune_snapshot(arg(1)),
        "pruneEvents" => host.prune_events(arg(1), (arg(3), arg(4)), arg(5)),
        "allocate" => retention::allocate(js, arg(1), arg(2), arg(3)),
        "count" => Ok(js.number(host.total(&arg(1))?)),
        "messages" => host.messages(arg(1), &arg(2)),
        "project" => host.project(arg(1), (arg(2), arg(4))),
        "effects" => host.effects(arg(1)),
        _ => Err(js.error("TypeError", "Unknown history image operation")),
    }
}

impl<J: Js> Images<J> {
    fn api(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn projection_cache(&self) -> JsResult<J> {
        let js = self.js;
        let caches = js.get(&self.api, "caches")?;
        let mut cache = js.call(&caches, "get", std::slice::from_ref(&self.policy))?;
        if js.is_undefined(&cache) {
            cache = js.new_instance("WeakMap", &[])?;
            js.call(&caches, "set", &[self.policy.clone(), cache.clone()])?;
        }
        Ok(cache)
    }

    fn placeholder(&self, image: J::Value) -> JsResult<J> {
        self.cached_placeholder(&self.projection_cache()?, image)
    }

    fn cached_placeholder(&self, cache: &J::Value, image: J::Value) -> JsResult<J> {
        let js = self.js;
        let cached = js.call_static(cache, "get", std::slice::from_ref(&image))?;
        if !js.is_undefined(&cached) {
            return Ok(cached);
        }
        let bytes = self.image_width(&image)?;
        let info = self.placeholder_info(&image, bytes.clone())?;
        use crate::history::image_constants::{
            DEFAULT_IMAGE_RETENTION_PLACEHOLDER, MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS,
        };
        let value = self.render(&info)?;
        let bound = MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS as f64;
        let text = match js.string_units(&value) {
            None => js.string(DEFAULT_IMAGE_RETENTION_PLACEHOLDER),
            Some(units) if units > bound => js.call_static(&value, "slice", &[js.number(0.), js.number(bound)])?,
            _ => value,
        };
        let placeholder = self.freeze(js.record(&[("type", js.string("text")), ("text", text)])?)?;
        let size = self.api("serializedBytes", std::slice::from_ref(&placeholder))?;
        let delta = js.numeric(&bytes).unwrap_or_default() - js.numeric(&size).unwrap_or_default();
        let projection = js.record(&[("placeholder", placeholder), ("delta", js.number(delta))])?;
        js.call_static(cache, "set", &[image, projection.clone()])?;
        Ok(projection)
    }

    fn placeholder_info(&self, image: &J::Value, bytes: J::Value) -> JsResult<J> {
        let js = self.js;
        let info = js.record(&[("sourceKind", js.get(&js.get(image, "source")?, "kind")?)])?;
        if js.equal(&js.get(&js.get(image, "source")?, "kind")?, &js.string("base64")) {
            js.define(&info, "mediaType", &js.get(&js.get(image, "source")?, "mediaType")?)?;
        }
        if js.type_of(&js.get(image, "detail")?) == Type::String {
            js.define(&info, "detail", &js.get(image, "detail")?)?;
        }
        js.define(&info, "serializedBytes", &bytes)?;
        self.freeze(info)
    }

    fn render(&self, info: &J::Value) -> JsResult<J> {
        let js = self.js;
        let value = match js.call(&self.policy, "placeholder", std::slice::from_ref(info)) {
            Ok(value) => value,
            Err(error) => {
                js.caught(error)?;
                return Ok(js.undefined());
            }
        };
        if js.type_of(&value) == Type::String {
            return Ok(value);
        }
        if js.equal(&js.opt_get(&value, "type")?, &js.string("text"))
            && js.type_of(&js.get(&value, "text")?) == Type::String
        {
            return js.get(&value, "text");
        }
        Ok(js.undefined())
    }

    fn result(&self, name: &str, value: J::Value, metrics: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.record(&[
            (name, value),
            ("metrics", self.freeze(js.get(metrics, "metrics")?)?),
            ("serializedBytesDelta", js.get(metrics, "serializedBytesDelta")?),
        ])
    }
}

fn at<J: Js>(js: J, target: &J::Value, key: &J::Value) -> JsResult<J> {
    js.call(&js.global_value("Reflect")?, "get", &[target.clone(), key.clone()])
}

fn index<J: Js>(js: J, array: &J::Value, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        return Ok(js.null());
    }
    Ok(js.number(js.numeric(&js.call(array, "push", &[value])?).unwrap_or_default() - 1.0))
}

// The journal consumes a typed summary, not a public projection with frozen
// metrics. Its image slots refer to already detached history events.
pub(super) fn stored<J: Js>(
    js: J,
    (api, policy): (J::Value, J::Value),
    event: J::Value,
    count: f64,
) -> JsResult<J, (J::Value, crate::image_retention::ImageRetentionSummary)> {
    Images { js, api, policy }.event_window(event, js.number(count))
}
