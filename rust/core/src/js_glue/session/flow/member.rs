//! One worker invocation. Keep private synchronous values in Rust. Only
//! reentrant callbacks share the JS cell for lazy data and accepted response.
use super::{Flow, Js, JsResult, inherited_tools};
use crate::js_glue::{promise::promise, request_facts, tool_flow::question};
mod callbacks;
mod settlement;
mod stores;

type Invocation<V> = (Worker<V>, Request<V>, Run<V>);
struct Worker<V> {
    owner: V,
    member: V,
    catalog: V,
    definition: V,
    driver: V,
    transport: V,
    visitor: V,
    signal: V,
    controls: V,
    policy: V,
    delivery: V,
    launch: V,
}
struct Request<V> {
    tools: V,
    callable: V,
    native: V,
    scope: V,
    broker: V,
    surface: V,
    bindings: V,
    schemas: V,
    available: V,
    request: V,
    ids: V,
    context: V,
    compaction: V,
}
struct Run<V> {
    slots: V,
    effects: V,
    observation: V,
    programs: V,
    cell: V,
}

impl<J: Js> Flow<J> {
    pub(super) fn member(self, lead: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let start = self.open_worker(&lead, args);
        promise(js, move |job| async move {
            let (worker, request, run) = start?;
            self.settle_worker(&job, (worker, request, run)).await
        })
    }
    fn open_worker(&self, lead: &J::Value, args: &[J::Value]) -> JsResult<J, Invocation<J::Value>> {
        let js = self.js;
        let [prepared, transport, parent, observer, controls, event] = args else {
            return Err(js.error("TypeError", "Missing worker arguments"));
        };
        let [owner, member, catalog] = js.read_slots(prepared, ["agent", "worker", "catalog"])?;
        let status = js.get_static(&catalog, "status")?;
        if js.type_of(&status) == crate::js_glue::Type::Object && !js.nullish(&status) {
            return Err(js.throw(js.named_error("TypeError", js.get_static(&status, "message")?)?));
        }
        let definition = js.get_static(&owner, "definition")?;
        let driver = js.get_static(prepared, "driver")?;
        let policy = js.get_static(&self.h("queueBindings", &[])?, "memberHost")?;
        // A team can observe only some runs of a worker.
        let fallback = js.is_undefined(event) && self.flag(&driver, "fallback")?;
        let mode = if js.is_undefined(event) && !fallback {
            js.string("direct")
        } else {
            js.get_static(&driver, "delivery")?
        };
        let delivery = js.get(
            &js.get_static(&policy, "delivery")?,
            &js.text(&mode).unwrap_or_default(),
        )?;
        let visitor = if self.flag(&delivery, "trace")? {
            let receiver = if fallback {
                js.get_static(&js.get_static(&owner, "options")?, "onEvent")?
            } else {
                self.bind(
                    &js.record_static(&[("member", member.clone()), ("event", event.clone())])?,
                    Self::worker_event,
                )?
            };
            self.h("openWorkerObservation", &[parent.clone(), receiver, observer.clone()])?
        } else {
            js.undefined()
        };
        let signal = js.opt_get_static(&visitor, "signal")?;
        let worker = Worker {
            owner,
            member,
            catalog,
            definition,
            driver,
            transport: transport.clone(),
            visitor,
            signal: if js.nullish(&signal) { parent.clone() } else { signal },
            controls: controls.clone(),
            policy,
            delivery,
            launch: js.get_static(prepared, "launch")?,
        };
        let request = self.worker_request(&worker, lead, prepared)?;
        let run = self.worker_run(&worker, &request)?;
        Ok((worker, request, run))
    }
    fn worker_request(
        &self,
        w: &Worker<J::Value>,
        lead: &J::Value,
        prepared: &J::Value,
    ) -> JsResult<J, Request<J::Value>> {
        let js = self.js;
        let tools = if self.flag(prepared, "useLeadTools")? {
            inherited_tools(js, &self.host, &self.state(lead)?)?
        } else {
            js.get_static(&w.catalog, "tools")?
        };
        let scope = js.get_static(
            if self.is(&w.driver, "scope", "setup")? {
                prepared
            } else {
                &w.transport
            },
            "toolScope",
        )?;
        let callable = self.select(js.opt_get_static(&scope, "slots")?, &tools)?;
        let native = if self.flag(&w.driver, "domain")? {
            js.get_static(&w.definition, "nativeTools")?
        } else {
            js.get_static(&w.policy, "emptyNative")?
        };
        // Replacement options can install a new profile between admission and drive.
        let profile = self.profile(&w.owner)?;
        let broker = self.broker(&w.owner, &profile)?;
        let [all, count, schemas] = self.worker_schemas(w, &profile, (&callable, &native))?;
        let [surface, bindings] = js.read_slots(&profile, ["surface", "bindings"])?;
        let available = js.call_static(&all, "slice", &[js.number(0.), count])?;
        let config = js.call_labeled(&w.owner, ("callConfig", "owner.callConfig"), &[])?;
        let system = self.worker_system(&w.owner, &profile, (&w.transport, &w.driver))?;
        let request = self.h(
            "memberRequest",
            &[
                w.definition.clone(),
                config,
                system,
                request_facts::tools(js, &schemas)?,
                w.signal.clone(),
            ],
        )?;
        let ids = self.worker_identity(&w.driver)?;
        let provider = js.get_static(&w.definition, "providerOptions")?;
        let context = if js.is_undefined(&provider) {
            js.undefined()
        } else {
            js.record_static(&[("providerOptions", provider)])?
        };
        let compaction = self.compaction(&w.owner, &profile)?;
        Ok(Request {
            tools,
            callable,
            native,
            scope,
            broker,
            surface,
            bindings,
            schemas,
            available,
            request,
            ids,
            context,
            compaction,
        })
    }
    fn worker_identity(&self, driver: &J::Value) -> JsResult<J> {
        let js = self.js;
        let ids = js.get_static(driver, "first")?;
        if js.nullish(&ids) {
            return self.h("memberIdentity", &[]);
        }
        js.set_static(driver, "first", &js.undefined())?;
        Ok(ids)
    }

    fn worker_schemas(
        &self,
        w: &Worker<J::Value>,
        profile: &J::Value,
        (tools, native): (&J::Value, &J::Value),
    ) -> JsResult<J, [J::Value; 3]> {
        let js = self.js;
        let native = if js.is_undefined(native) {
            js.get_static(&js.get_static(&w.owner, "definition")?, "nativeTools")?
        } else {
            native.clone()
        };
        let [layout, interactive] = js.read_slots(profile, ["surface", "interactive"])?;
        if !js.is_undefined(&w.launch)
            && self.flag(&w.launch, "callableOnly")?
            && js.equal(&js.get_static(&layout, "trailing")?, &js.number(0.))
        {
            let all = self.h(
                "projectCallable",
                &[tools.clone(), js.get_static(&self.host, "toolSchema")?],
            )?;
            let mut model = js.elements(&all)?;
            let count = js.number(model.len() as f64);
            model.extend(js.elements(&self.h("handles", &[native])?)?);
            return Ok([all, count, js.array(&model)?]);
        }
        self.project_surface(layout, interactive, (tools, native))
    }
    fn worker_system(
        &self,
        owner: &J::Value,
        profile: &J::Value,
        (transport, driver): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let caller = js.get_static(transport, "caller")?;
        let prompt = js.opt_get_static(&caller, "prompt")?;
        let instructions = if js.is_undefined(&prompt) {
            js.get_static(transport, "instructions")?
        } else {
            prompt
        };
        let domain = js.get_static(driver, "domain")?;
        let skills = js.is_undefined(&domain) || js.truthy(&domain);
        self.system(owner, profile, (instructions, skills))
    }
    fn worker_run(&self, w: &Worker<J::Value>, r: &Request<J::Value>) -> JsResult<J, Run<J::Value>> {
        let js = self.js;
        let option = |key| js.get_static(&js.get_static(&w.owner, "options")?, key);
        let programs = self.program_config([
            option("experimentalPrograms")?,
            r.native.clone(),
            js.get_static(&w.definition, "toolChoice")?,
            js.opt_get_static(&r.scope, "restrictDomain")?,
        ])?;
        let enabled = !js.is_undefined(&programs);
        let question = if enabled {
            let interactive = js.get_static(&w.driver, "interactive")?;
            question::tool(js, &self.host, [interactive, r.broker.clone()])?
        } else {
            js.undefined()
        };
        let observation = if self.flag(&w.driver, "observe")? {
            option("observation")?
        } else {
            js.undefined()
        };
        let registry = option("registry")?;
        let cell = self.worker_cell(w, r, enabled.then_some(question))?;
        self.worker_store(&cell, option("history")?)?;
        let slots = self.worker_slots(w, r, (&cell, &observation, enabled))?;
        let effects = self.h(
            "runEffects",
            &[
                registry,
                r.request.clone(),
                r.tools.clone(),
                r.context.clone(),
                js.undefined(),
                slots.clone(),
                js.get_static(&r.ids, "firstModel")?,
            ],
        )?;
        js.set_static(&cell, "effects", &effects)?;
        Ok(Run {
            slots,
            effects,
            observation,
            programs,
            cell,
        })
    }
    fn worker_slots(
        &self,
        w: &Worker<J::Value>,
        r: &Request<J::Value>,
        (cell, observation, enabled): (&J::Value, &J::Value, bool),
    ) -> JsResult<J> {
        let js = self.js;
        let slots = self.h(
            "workerSlots",
            &[
                w.owner.clone(),
                r.ids.clone(),
                w.member.clone(),
                w.driver.clone(),
                observation.clone(),
            ],
        )?;
        let fields = [
            ("listen", js.opt_get_static(&w.visitor, "settled")?),
            (
                "discoverSkills",
                if self.flag(&w.driver, "discover")? {
                    self.bind(cell, Self::discover_worker)?
                } else {
                    js.undefined()
                },
            ),
            (
                "programHost",
                if enabled {
                    self.worker_program(cell)?
                } else {
                    js.undefined()
                },
            ),
            (
                "captureRequestCatalog",
                if enabled {
                    self.bind(cell, Self::worker_catalog)?
                } else {
                    js.undefined()
                },
            ),
            (
                "trailingSchemas",
                if self.flag(&w.driver, "domain")? {
                    js.get_static(&r.bindings, "trailingSchemas")?
                } else {
                    js.get_static(&r.surface, "trailing")?
                },
            ),
            ("managedControl", self.bind(cell, Self::worker_control)?),
            ("lifecycle", js.get_static(&w.catalog, "lifecycle")?),
        ];
        js.extend(&slots, &fields)?;
        self.finish_slots((w, r), cell, slots)
    }
    fn finish_slots(
        &self,
        (w, r): (&Worker<J::Value>, &Request<J::Value>),
        cell: &J::Value,
        slots: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let maintain = if js.equal(&r.compaction, &js.boolean(false)) {
            js.undefined()
        } else {
            self.bind(cell, Self::maintain_worker)?
        };
        self.h(
            "workerOptions",
            &[
                slots,
                r.broker.clone(),
                w.member.clone(),
                maintain,
                w.owner.clone(),
                request_facts::owner_rules(js)?,
            ],
        )
    }
    fn worker_cell(&self, w: &Worker<J::Value>, r: &Request<J::Value>, question: Option<J::Value>) -> JsResult<J> {
        let js = self.js;
        let mut fields = vec![
            ("data", js.undefined()),
            ("response", js.undefined()),
            ("accepted", js.boolean(false)),
            ("signal", w.signal.clone()),
            ("member", w.member.clone()),
            ("controls", w.controls.clone()),
            ("caller", js.get_static(&w.transport, "caller")?),
            ("visitor", w.visitor.clone()),
            ("delivery", w.delivery.clone()),
            ("effects", js.undefined()),
        ];
        if question.is_some()
            || !js.equal(&r.compaction, &js.boolean(false))
            || js.is_undefined(&w.launch)
            || self.flag(&w.driver, "discover")?
        {
            fields.extend([
                ("transport", w.transport.clone()),
                ("owner", w.owner.clone()),
                ("driver", w.driver.clone()),
                ("request", r.request.clone()),
                ("compaction", r.compaction.clone()),
                ("tools", r.available.clone()),
                ("schemas", r.schemas.clone()),
                ("callable", r.callable.clone()),
                ("surface", r.surface.clone()),
                ("question", question.unwrap_or_else(|| js.undefined())),
            ]);
        }
        js.record_static(&fields)
    }
}
