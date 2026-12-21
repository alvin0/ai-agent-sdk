//! Admission and local transitions for an undecorated, prepared HTTP stream.
//! Host values are retained only for the codec, transport and public callbacks.
use super::{Js, JsResult, Open};
use crate::io::bridge::{BridgeTask, SyncEffects};
use crate::provider_http::{PreparedBody, copilot};
use serde_json::{Value, json};

pub(super) struct Plan<J: Js> {
    pub(super) operation: JsResult<J, std::rc::Rc<copilot::Operation>>,
    pub(super) dual: bool,
}

pub(super) struct Dispatch<J: Js> {
    caller: J::Value,
    route: copilot::Route,
}

impl<J: Js> Plan<J> {
    pub(super) fn admit(
        state: &Open<J>,
        [provider, model]: [J::Value; 2],
        api: &J::Value,
        (pipeline, transport, dual): (super::Pipeline<'_, J::Value>, Value, bool),
    ) -> JsResult<J, Self> {
        let js = state.js;
        let Some(build) = &state.build else {
            return Err(js.error("Error", "Missing prepared operation"));
        };
        if dual
            && let Some(session) = build.session()
            && let (Some(display), Some(route), Some(id)) =
                (js.text(&state.display_name), js.text(&provider), js.text(&model))
            && let Some(operation) = session.matching([&display, &route, &id], &transport, pipeline.bounds)
        {
            let attempt = js.opt_get_static(&state.context, "startProviderAttempt")?;
            if operation.flags() == (!js.is_undefined(&attempt), !js.is_undefined(&build.classifier)) {
                return Ok(Self {
                    operation: Ok(operation),
                    dual,
                });
            }
        }
        // No transport or SSE policy result makes a round trip through
        // JS. Only host values that can participate in serialization do.
        let packet = js.call_static(
            api,
            "captureHttpOperation",
            &[
                state.display_name.clone(),
                provider,
                model,
                state.connection.clone(),
                pipeline.idle,
                pipeline.codec,
                state.context.clone(),
                build.classifier.clone(),
            ],
        )?;
        let packet = copilot::Admission {
            text: js.text(&packet).unwrap_or_default(),
            transport,
            sse: pipeline.bounds.clone(),
        };
        // Only the dual protocol resolves fixed endpoints locally. Other
        // protocols must not read baseUrl until their own endpoint effect.
        let base = if dual {
            js.text(&js.get_static(&state.connection, "baseUrl")?)
                .unwrap_or_default()
        } else {
            String::new()
        };
        let operation = build.capture(packet, base);
        // Generic admission failures belong to the stream, whereas a dual
        // provider reports malformed admission synchronously at preparation.
        if dual {
            return Ok(Self {
                operation: Ok(operation?),
                dual,
            });
        }
        Ok(Self { operation, dual })
    }

    pub(super) fn start(
        self,
        (sync, body): (SyncEffects, PreparedBody),
        caller: J::Value,
    ) -> JsResult<J, (BridgeTask, Option<Dispatch<J>>)> {
        let (task, route) = self.operation?.start(sync, body);
        Ok((task, self.dual.then_some(Dispatch { caller, route })))
    }
}

impl<J: Js> Dispatch<J> {
    pub(super) fn advance(&self, state: &Open<J>, name: &str, value: &Value) -> JsResult<J, Option<Value>> {
        let js = state.js;
        let Some(build) = &state.build else { return Ok(None) };
        match name {
            "body" => {
                // The prepared encoder retains either the exact fetch string or
                // an asynchronous transform. Only the latter needs a reaction.
                let Some((wire, bytes)) = build.retained(self.caller.clone())? else {
                    return Ok(None);
                };
                let _ = state.encoded.set(wire);
                Ok(Some(json!({"retainedBytes":bytes})))
            }
            "endpoint" => {
                let path = build.path()?;
                if let Some(endpoint) = js.text(&path).and_then(|path| self.route.resolve(&path)) {
                    return Ok(Some(endpoint));
                }
                let base = js.get_static(&state.connection, "baseUrl")?;
                let url = state.endpoint_path(base, path)?;
                Ok(Some(super::super::values::json_value(js, url)?))
            }
            "endAttempt" => {
                state.end_attempt(super::super::values::js_value(js, value)?)?;
                Ok(Some(Value::Null))
            }
            _ => Ok(None),
        }
    }
}
