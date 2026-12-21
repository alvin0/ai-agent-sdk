use super::{Decision, argument, default};
use crate::js_glue::{Js, JsResult, Type, promise::promise};

impl<J: Js> Decision<J> {
    /// Public decision-adapter helpers whose JavaScript facades only forward.
    pub(super) fn surface(&self, name: &str, args: &[J::Value]) -> Option<JsResult<J>> {
        let js = self.js;
        let at = |index| argument(js, args, index);
        Some(match name {
            "gate" => self.gate(&at(0), at(1), at(2)),
            "definePlugin" => self.define_plugin(&at(0)),
            "decisionError" => {
                let code = if js.truthy(&at(1)) {
                    "MALFORMED_RESPONSE"
                } else {
                    "INVALID_REQUEST"
                };
                Err(self.error(&js.text(&at(0)).unwrap_or_default(), code))
            }
            "identifierPolicy" => {
                let response = default(js, at(2), || js.boolean(false));
                js.array(&[at(0), at(1), response])
                    .and_then(|input| self.policy("identifier", input))
            }
            "adapterList" => js.array(&[]).and_then(|models| self.resolved(models)),
            "adapterResolve" => js
                .record(&[("provider", at(0)), ("id", at(1)), ("name", at(1))])
                .and_then(|model| self.resolved(model)),
            "adapterPrepare" => self.adapter_prepare([at(0), at(1), at(2), at(3), at(4)]),
            _ => return None,
        })
    }

    fn resolved(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&js.global_value("Promise")?, "resolve", &[value])
    }

    fn gate(&self, kind: &J::Value, answer: J::Value, policy: J::Value) -> JsResult<J> {
        let js = self.js;
        let operation = match js.text(kind).as_deref() {
            Some("choice") => "choiceGate",
            Some("boolean") => "booleanGate",
            _ => return Err(js.error("TypeError", "Unknown decision gate")),
        };
        let input = js.array(&[answer, policy])?;
        self.freeze(self.policy(operation, input)?)
    }

    fn define_plugin(&self, definition: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.policy(
            "identifier",
            js.array(&[js.get(definition, "id")?, js.string("Plugin id"), js.boolean(false)])?,
        )?;
        let routes = js.get(definition, "routes")?;
        self.policy(
            "routes",
            js.record(&[
                ("routes", routes.clone()),
                (
                    "message",
                    js.string("Decision plugin routes must be non-empty and unique"),
                ),
            ])?,
        )?;
        if js.type_of(&js.get(definition, "setup")?) != Type::Function {
            let error = js.new_instance("Error", &[js.string("Decision plugin requires setup")])?;
            return Err(js.throw(error));
        }
        let plugin = js.object()?;
        js.spread(&plugin, definition.clone())?;
        let copied = js.call(&js.global_value("Array")?, "from", &[routes])?;
        js.set(&plugin, "routes", &self.freeze(copied)?)?;
        js.set(&plugin, "kind", &js.string("decision-provider-plugin"))?;
        js.set(&plugin, "apiVersion", &js.number(1.0))?;
        self.freeze(plugin)
    }

    fn adapter_prepare(&self, [adapter, provider, model, signal, context]: [J::Value; 5]) -> JsResult<J> {
        let js = self.js;
        let host = self.clone();
        promise(js, |job| async move {
            let resolving = js.call(&adapter, "resolveModel", &[provider.clone(), model.clone(), signal]);
            let info = job.wait_result(resolving).await?;
            // Register one route. The host can forward an exact identity
            // match without another Rust callback. All other targets still
            // pass through preparedTarget with the original observed values.
            let check = js.function5(move |[api, expected_provider, expected_model, provider, model]| {
                Decision { js, api }.policy(
                    "preparedTarget",
                    js.record_static(&[
                        ("provider", provider),
                        ("model", model),
                        ("expectedProvider", expected_provider),
                        ("expectedModel", expected_model),
                    ])?,
                )
            })?;
            let check = js.call_static(
                &check,
                "bind",
                &[js.undefined(), host.api.clone(), provider.clone(), model.clone()],
            )?;
            let evaluate = host.hook("registerDecisionRoute", &[adapter, provider, model, context, check])?;
            host.freeze(js.record(&[("model", info), ("evaluate", evaluate)])?)
        })
    }
}
