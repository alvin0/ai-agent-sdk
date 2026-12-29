//! Attach an adapter, transport or registry stream and start the first pull.
use super::{Args, Js, JsResult, Run};
use crate::run_engine::host_plan::{ModelRoute, Plan};

// Only the attached stream escapes dispatch. Retain the opening handles on
// the Rust stack, including the initial identity consumed by either route.
struct Opening<V> {
    controller: V,
    scope: V,
    initial: V,
    request: V,
    call: V,
}

impl<J: Js> Run<J> {
    pub(super) fn dispatch(&self, [id, input, ms, plan]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let controller = j.new_instance("AbortController", &[])?;
        let scope = self.host("runAbortScope", &[controller.clone(), self.get("signal")?])?;
        let call = self.host("copyRequest", std::slice::from_ref(&input))?;
        j.set_static(&call, "signal", &j.get_static(&scope, "signal")?)?;
        self.put("openedModel", &j.boolean(true))?;
        for key in ["report", "accountingStop", "timing"] {
            self.put(key, &j.undefined())?;
        }
        if !j.is_undefined(&self.direct("usagePolicy")?) {
            self.put("lastRequest", &call)?;
        }
        let port = j.text(&plan).and_then(|name| {
            use serde::{Deserialize, de::value};
            Plan::deserialize(value::StrDeserializer::<value::Error>::new(&name)).ok()
        });
        // The registry has to refuse a request without the name of a model.
        let named = j.truthy(&j.get_static(&input, "model")?);
        let [lookup, fallback] = Plan::sources(port, named);
        let adapter = if lookup {
            self.host(
                "runEngineAdapter",
                &[self.get("registry")?, j.get_static(&input, "provider")?],
            )?
        } else {
            j.undefined()
        };
        let direct = !j.is_undefined(&self.parent("direct")?);
        let choices = [direct, j.truthy(&adapter), fallback];
        let context = self.get("context")?;
        let route = ModelRoute::select(choices, || self.observed_context(&context))?;
        let initial = self.take("first")?;
        let transport = if route == ModelRoute::Transport {
            self.host(
                "transportRegistration",
                &[self.get("registry")?, j.get_static(&input, "provider")?],
            )?
        } else {
            j.undefined()
        };
        let opening = Opening {
            controller,
            scope,
            initial,
            request: input,
            call,
        };
        if route.resolve(|| j.truthy(&transport)) == ModelRoute::Registry {
            if let Err(e) = self.registry_stream(&opening) {
                j.call_static(&opening.scope, "dispose", &[])?;
                return Err(e);
            }
        } else {
            let timing = self.direct_timing(opening.initial.clone())?;
            if let Err(e) = self.direct_stream(&opening, &timing, (adapter, transport)) {
                j.call_static(&opening.scope, "dispose", &[])?;
                return self.failure(id, timing, (j.caught(e)?, j.array(&[])?));
            }
        }
        self.call("pull", &[id, ms])
    }
    fn observed_context(&self, context: &J::Value) -> JsResult<J, bool> {
        let j = self.js;
        Ok(j.truthy(&j.opt_get_static(context, "observation")?) || j.truthy(&j.opt_get_static(context, "scope")?))
    }
    pub(super) fn direct_timing(&self, initial: J::Value) -> JsResult<J> {
        let j = self.js;
        let identity = if j.nullish(&initial) {
            self.host("modelIdentity", &[])?
        } else {
            initial
        };
        j.record_static(&[
            ("spanId", j.get_static(&identity, "spanId")?),
            ("modelCallId", j.get_static(&identity, "modelCallId")?),
            ("started", self.host("runStamp", &[])?),
        ])
    }
    fn attach(&self, opening: &Opening<J::Value>, source: J::Value, publication: J::Value) -> JsResult<J, ()> {
        let active = self.host(
            "attachModel",
            &[
                source,
                opening.controller.clone(),
                self.js.get_object_static(&opening.scope, "dispose")?,
                super::cursor::open(self.js, true)?,
                publication,
            ],
        )?;
        self.put("stream", &active)
    }
    fn registry_stream(&self, opening: &Opening<J::Value>) -> JsResult<J, ()> {
        let j = self.js;
        let start = self.host("runStamp", &[])?;
        // int32y run-engine-model.ts:157
        let registry = self.get("registry")?;
        let stream = j.get_static(&registry, "stream")?;
        let handle = j
            .invoke(&stream, &registry, &[opening.call.clone(), self.provider_context()?])
            .or_else(|e| j.member_failure(&stream, "registry.stream", e))?;
        let mut id = j.get_static(&handle, "modelCallId")?;
        if j.nullish(&id) {
            // A bare async iterable has no registry read in flight when the first delta is delivered.
            self.put("pullWindow", &j.undefined())?;
            id = j.opt_get_static(&opening.initial, "modelCallId")?;
        }
        if j.nullish(&id) {
            id = self.host("runTraceId", &[])?;
        }
        let mut span = j.opt_get_static(&opening.initial, "spanId")?;
        if j.nullish(&span) {
            span = self.host("runSpanId", &[])?;
        }
        let timing = j.record_static(&[("modelCallId", id), ("spanId", span), ("started", start)])?;
        self.attach(
            opening,
            handle.clone(),
            self.host(
                "registryStream",
                &[j.string("registry"), handle, opening.request.clone(), timing],
            )?,
        )
    }
    fn transport_context(&self, timing: &J::Value) -> JsResult<J> {
        let j = self.js;
        let context = self.get("context")?;
        let ctx = self.host("copy", std::slice::from_ref(&context))?;
        let correlation = self.host("copy", &[j.opt_get_static(&context, "correlation")?])?;
        j.set_static(&correlation, "parentSpanId", &self.direct("parentSpanId")?)?;
        for k in ["spanId", "modelCallId"] {
            j.set_static(&correlation, k, &j.get_static(timing, k)?)?;
        }
        j.set_static(&ctx, "correlation", &correlation)?;
        Ok(ctx)
    }
    fn direct_stream(
        &self,
        opening: &Opening<J::Value>,
        timing: &J::Value,
        (adapter, transport): (J::Value, J::Value),
    ) -> JsResult<J, ()> {
        let j = self.js;
        let source = if j.truthy(&adapter) {
            // int32y run-engine-model.ts:170
            let context = self.direct_context(timing)?;
            j.call_labeled(&adapter, ("stream", "adapter.stream"), &[opening.call.clone(), context])?
        } else {
            let context = self.transport_context(timing)?;
            self.stream_transport(&transport, opening.call.clone(), (context, timing))?
        };
        self.attach(
            opening,
            source,
            j.record_static(&[("kind", j.string("direct")), ("timing", timing.clone())])?,
        )
    }
}
