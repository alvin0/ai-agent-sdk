use super::configuration::{BODY_SERIALIZER, marker_value};
use super::values::{descriptor, freeze, js_value, json_value, policy};
use crate::js_glue::{Js, JsResult};
use serde_json::{Value, json};
use std::slice::from_ref;

pub(super) fn project<J: Js>(js: J, side: J::Value, dialect: J::Value, hooks: &J::Value) -> JsResult<J> {
    let side = json!(js.text(&side));
    let result = policy((js, hooks), "copilot:projectDialect", &side, |_, keys| {
        projection(js, &dialect, &keys)
    })?;
    js_value(js, &result)
}

pub(super) fn build<J: Js>(js: J, [options, reusable, _]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let router = js.get_static(&options, "router")?;
    let responses = js.get_static(&options, "responses")?;
    let chat = js.get_static(&options, "chat")?;
    let observer = js.get_static(&options, "onDecision")?;
    let shared = js.truthy(&reusable);
    let template = template(js, &hooks, [responses, chat], shared)?;
    let object = js.global_value("Object")?;
    let state = js.call_static(&object, "create", &[template])?;
    js.set_static(&state, "router", &router)?;
    js.set_static(&state, "observer", &observer)?;
    let resolved = if shared {
        js.new_instance("WeakMap", &[])?
    } else {
        js.undefined()
    };
    js.set_static(&state, "resolved", &resolved)?;
    let forward = js.get_static(&state, "forward")?;
    let method = |action: &str| js.call_static(&forward, "bind", &[js.undefined(), state.clone(), js.string(action)]);
    let endpoint = method("endpointPath")?;
    let serialize = method("serialize")?;
    let translate = method("translate")?;
    for (target, key, action) in [
        (&serialize, "bodyMarker", "serializeBody"),
        (&translate, "codecMarker", "codec"),
    ] {
        let marker = js.get_static(&state, key)?;
        if !js.is_undefined(&marker) {
            js.call_static(
                &object,
                "defineProperty",
                &[target.clone(), marker, js.record_static(&[("value", method(action)?)])?],
            )?;
        }
    }
    let definition = js.record_static(&[
        ("id", js.get_static(&hooks, "id")?),
        ("defaultDialect", js.get_static(&hooks, "defaultDialect")?),
        ("endpointPath", endpoint),
        ("serialize", serialize),
        ("translate", translate),
    ])?;
    if js.truthy(&js.get_static(&state, "hasHeaders")?) {
        let headers = method("protocolHeaders")?;
        js.set_static(&definition, "protocolHeaders", &headers)?;
    }
    if shared {
        super::copilot_install::define_bound(js, hooks, definition)
    } else {
        js.call_static(&hooks, "defineWireProtocol", &[definition])
    }
}

// Only the private adapter path supplies the same immutable built-in
// protocols. Never retain a public subprotocol, a route or an observer.
fn template<J: Js>(js: J, hooks: &J::Value, [responses, chat]: [J::Value; 2], shared: bool) -> JsResult<J> {
    if shared {
        let prior = crate::js_glue::callback::slot(js, hooks, "dualTemplate")?;
        if !js.is_undefined(&prior) {
            let pair = js.get_static(&prior, "protocols")?;
            if js.equal(&js.get_static(&pair, "responses")?, &responses)
                && js.equal(&js.get_static(&pair, "chat")?, &chat)
            {
                return Ok(prior);
            }
        }
    }
    let marker = js.call(
        &js.global_value("Symbol")?,
        "for",
        &[js.string("@alvin0/ai-agent-sdk/provider-http-codec")],
    )?;
    let pair = |a, b| js.record_static(&[("responses", a), ("chat", b)]);
    let protocols = pair(responses.clone(), chat.clone())?;
    let codec_responses = attached_codec(js, &responses, marker.clone())?;
    let codec_chat = attached_codec(js, &chat, marker.clone())?;
    let header_responses = js.get_static(&responses, "protocolHeaders")?;
    let header_chat = js.get_static(&chat, "protocolHeaders")?;
    let codec = if !js.is_undefined(&codec_responses) && !js.is_undefined(&codec_chat) {
        marker
    } else {
        js.undefined()
    };
    let has_headers = !js.is_undefined(&header_responses) || !js.is_undefined(&header_chat);
    let template = freeze(
        js,
        js.record_static(&[
            ("hooks", hooks.clone()),
            ("protocols", protocols),
            ("forward", forward(js, hooks)?),
            ("bodyMarker", body_marker(js, [&responses, &chat])?),
            ("codecMarker", codec),
            ("hasHeaders", js.boolean(has_headers)),
            ("codecs", pair(codec_responses, codec_chat)?),
            ("headers", pair(header_responses, header_chat)?),
        ])?,
    )?;
    if shared {
        js.set_static(hooks, "dualTemplate", &template)?;
    }
    Ok(template)
}

fn body_marker<J: Js>(js: J, protocols: [&J::Value; 2]) -> JsResult<J> {
    for protocol in protocols {
        let value = marker_value(js, &js.get_static(protocol, "serialize")?, BODY_SERIALIZER)?;
        if js.type_of(&value) != crate::js_glue::Type::Function {
            return Ok(js.undefined());
        }
    }
    js.call(&js.global_value("Symbol")?, "for", &[js.string(BODY_SERIALIZER)])
}

fn forward<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let forward = crate::js_glue::callback::slot(js, hooks, "dualMethod")?;
    let forward = if js.is_undefined(&forward) {
        let forward = js.function5(move |[state, action, a, b, c]| {
            let dual = Dual { js, state };
            let name = js.text(&action).unwrap_or_default();
            if name == "protocolHeaders" {
                dual.headers(a)
            } else {
                dual.dispatch(&name, &[a, b, c])
            }
        })?;
        js.set_static(hooks, "dualMethod", &forward)?;
        forward
    } else {
        forward
    };
    Ok(forward)
}

struct Dual<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Dual<J> {
    fn dispatch(&self, action: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let translating = action == "translate";
        let request = argument(js, args, usize::from(translating));
        let dialect = if translating {
            js.undefined()
        } else {
            argument(js, args, 1)
        };
        let resolved = js.get_static(&self.state, "resolved")?;
        let cached = self.cache(&resolved, &dialect)?;
        let prior = if js.is_undefined(&cached) {
            js.undefined()
        } else {
            js.call_static(&cached, "get", &[model(js, &request)?])?
        };
        let observer = js.get_static(&self.state, "observer")?;
        if !js.is_undefined(&prior) && (action != "endpointPath" || js.is_undefined(&observer)) {
            let side = js.get_static(&prior, "0")?;
            return self.invoke((action, args), [side, js.get_static(&prior, "1")?]);
        }
        let mut dispatch = Dispatch {
            dual: self,
            action,
            args,
            request,
            dialect,
            cache: cached,
            resolved,
            prior,
            observer,
            defaults: js.undefined(),
            decision: js.undefined(),
            output: js.undefined(),
        };
        let hooks = js.get_static(&self.state, "hooks")?;
        policy(
            (js, &hooks),
            "copilot:dualDispatch",
            &json!(action),
            |effect, payload| dispatch.effect(effect, &payload),
        )?;
        Ok(dispatch.output)
    }

    fn headers(&self, dialect: J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = js.get_static(&self.state, "hooks")?;
        let methods = js.get_static(&self.state, "headers")?;
        let present = json!([
            !js.is_undefined(&js.get_static(&methods, "responses")?),
            !js.is_undefined(&js.get_static(&methods, "chat")?),
        ]);
        let mut base = js.undefined();
        let mut headers = js.object()?;
        let same = policy((js, &hooks), "copilot:dualHeaders", &present, |kind, data| match kind {
            "projection" => projection(js, &dialect, &data),
            "defaults" => {
                base = self.defaults(&data)?;
                Ok(Value::Null)
            }
            "headers" => {
                let side = plan_side(&data);
                let method = js.get(&methods, side)?;
                let value = js.invoke(&method, &js.undefined(), &[materialize(js, &base, &data)?])?;
                let value = if js.nullish(&value) { js.object()? } else { value };
                if side == "responses" {
                    headers = value.clone();
                }
                json_value(js, value)
            }
            _ => Err(js.error("TypeError", "Unknown Copilot header effect")),
        })?;
        let output = js.object()?;
        if same == true {
            js.spread(&output, headers)?;
        }
        freeze(js, output)
    }

    fn protocol(&self, side: &str) -> JsResult<J> {
        self.js.get(&self.js.get_static(&self.state, "protocols")?, side)
    }

    fn cache(&self, resolved: &J::Value, dialect: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(resolved) || js.is_undefined(dialect) {
            return Ok(js.undefined());
        }
        let cached = js.call_static(resolved, "get", from_ref(dialect))?;
        if js.nullish(&cached) {
            js.new_instance("Map", &[])
        } else {
            Ok(cached)
        }
    }

    fn defaults(&self, plan: &Value) -> JsResult<J> {
        let js = self.js;
        let protocol = self.protocol(plan_side(plan))?;
        let base = js.object()?;
        js.spread(&base, js.get_static(&protocol, "defaultDialect")?)?;
        if plan.get(1) == Some(&Value::Bool(true)) {
            js.call(
                &js.global_value("Reflect")?,
                "deleteProperty",
                &[base.clone(), js.string("reasoningSummary")],
            )?;
        }
        Ok(base)
    }

    fn invoke(&self, (action, args): (&str, &[J::Value]), [side, dialect]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        let side = js.text(&side).unwrap_or_default();
        match action {
            "codec" => {
                let output = js.object()?;
                js.spread(&output, js.get(&js.get_static(&self.state, "codecs")?, &side)?)?;
                js.set_static(&output, "dialect", &dialect)?;
                Ok(output)
            }
            "translate" => js.call(
                &self.protocol(&side)?,
                action,
                &[argument(js, args, 0), argument(js, args, 1), argument(js, args, 2)],
            ),
            "serializeBody" => {
                let protocol = self.protocol(&side)?;
                let body = marker_value(js, &js.get_static(&protocol, "serialize")?, BODY_SERIALIZER)?;
                js.invoke(&body, &protocol, &[argument(js, args, 0), dialect])
            }
            _ => js.call(&self.protocol(&side)?, action, &[argument(js, args, 0), dialect]),
        }
    }
}

struct Dispatch<'a, J: Js> {
    dual: &'a Dual<J>,
    action: &'a str,
    args: &'a [J::Value],
    request: J::Value,
    dialect: J::Value,
    cache: J::Value,
    resolved: J::Value,
    prior: J::Value,
    observer: J::Value,
    defaults: J::Value,
    decision: J::Value,
    output: J::Value,
}

impl<J: Js> Dispatch<'_, J> {
    fn effect(&mut self, kind: &str, data: &Value) -> JsResult<J, Value> {
        let js = self.dual.js;
        match kind {
            "decide" => {
                let router = js.get_static(&self.dual.state, "router")?;
                self.decision = js.call_static(&router, "decide", &[model(js, &self.request)?])?;
                if data != &Value::Bool(true) {
                    return self.endpoint();
                }
            }
            "report" => {
                if !js.nullish(&self.observer) {
                    let _ = js.invoke(&self.observer, &js.undefined(), from_ref(&self.decision));
                }
            }
            "endpoint" => return self.endpoint(),
            "cachedDialect" => return Ok(json!(self.cached(&js_value(js, data)?)?)),
            "defaults" => self.defaults = self.dual.defaults(data)?,
            "projection" => return projection(js, &self.dialect, data),
            "translate" => {
                self.output = self
                    .dual
                    .invoke((self.action, self.args), [js_value(js, data)?, js.undefined()])?;
            }
            "invoke" => self.invoke(data)?,
            _ => return Err(js.error("TypeError", "Unknown Copilot protocol effect")),
        }
        Ok(Value::Null)
    }

    fn endpoint(&self) -> JsResult<J, Value> {
        let js = self.dual.js;
        json_value(js, js.get_static(&self.decision, "endpoint")?)
    }

    fn cached(&self, side: &J::Value) -> JsResult<J, bool> {
        let js = self.dual.js;
        Ok(js.equal(&js.opt_get_static(&self.prior, "0")?, side))
    }

    fn invoke(&mut self, plan: &Value) -> JsResult<J, ()> {
        let js = self.dual.js;
        let side = js.string(plan_side(plan));
        let dialect = if self.cached(&side)? {
            js.get_static(&self.prior, "1")?
        } else {
            materialize(js, &self.defaults, plan)?
        };
        if !js.is_undefined(&self.cache) && !js.is_undefined(&self.dialect) {
            let pair = js.array(&[side.clone(), dialect.clone()])?;
            js.call_static(&self.cache, "set", &[model(js, &self.request)?, pair])?;
            js.call_static(&self.resolved, "set", &[self.dialect.clone(), self.cache.clone()])?;
        }
        self.output = self.dual.invoke((self.action, self.args), [side, dialect])?;
        Ok(())
    }
}

fn projection<J: Js>(js: J, dialect: &J::Value, keys: &Value) -> JsResult<J, Value> {
    let record = js.object()?;
    for key in keys.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let value = js.get(dialect, key)?;
        let value = if key == "include" {
            js.call(&js.global_value("Array")?, "from", &[value])?
        } else {
            value
        };
        js.set(&record, key, &value)?;
    }
    json_value(js, record)
}

fn materialize<J: Js>(js: J, defaults: &J::Value, plan: &Value) -> JsResult<J> {
    let dialect = js.object()?;
    js.spread(&dialect, defaults.clone())?;
    js.spread(&dialect, js_value(js, plan.get(2).unwrap_or(&Value::Null))?)?;
    freeze(js, dialect)
}

fn model<J: Js>(js: J, request: &J::Value) -> JsResult<J> {
    js.get(&js.get_static(request, "model")?, "id")
}

fn plan_side(plan: &Value) -> &str {
    plan.get(0).and_then(Value::as_str).unwrap_or_default()
}

fn argument<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

fn attached_codec<J: Js>(js: J, side: &J::Value, marker: J::Value) -> JsResult<J> {
    js.opt_get_static(&descriptor(js, &js.get_static(side, "translate")?, marker)?, "value")
}
