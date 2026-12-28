use super::{Flow, Invocation, Js, JsResult, Request, Run, Worker};
use crate::js_glue::{promise::Scope, session::flow::failure};

impl<J: Js> Flow<J> {
    pub(super) async fn settle_worker(
        &self,
        job: &Scope<J>,
        (worker, request, run): Invocation<J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let pending = self.start_worker(&worker, &request, &run);
        let visitor = worker.visitor.clone();
        drop((worker, request));
        let (cell, effects) = (run.cell, run.effects);
        drop((run.slots, run.programs, run.observation));
        let result = match pending {
            Err(e) => Err(e),
            Ok((first, second)) => self.wait_worker(job, &cell, (first, second)).await,
        };
        let close = match js.call_labeled(&effects, ("close", "effects.close"), &[]) {
            Ok(pending) => job.wait_result(Ok(pending)).await,
            Err(e) => Err(e),
        };
        let result = match close {
            Ok(_) => result,
            Err(e) => self.worker_failure(&cell, e),
        };
        self.publish_history(&cell)?;
        crate::js_glue::engine_handles::release(js, &js.get_static(&cell, "data")?)?;
        if !js.nullish(&visitor) {
            js.call_static(&visitor, "dispose", &[])?;
        }
        result
    }
    async fn wait_worker(
        &self,
        job: &Scope<J>,
        cell: &J::Value,
        (first, second): (J::Value, Option<J::Value>),
    ) -> JsResult<J> {
        let output = job.wait_result(Ok(first)).await?;
        if let Some(result) = second {
            job.wait_result(Ok(result)).await?;
        } else {
            self.accept_worker(cell, &[output])?;
        }
        self.js.get_static(cell, "response")
    }
    fn start_worker(
        &self,
        w: &Worker<J::Value>,
        r: &Request<J::Value>,
        run: &Run<J::Value>,
    ) -> JsResult<J, (J::Value, Option<J::Value>)> {
        let js = self.js;
        let drive = js.get_static(&w.transport, "drive")?;
        let input = self.worker_input(w, r, run)?;
        let publish = if js.is_undefined(&w.visitor) {
            // A packet can have an observable getter even without a visitor.
            js.entry("unobservedMemberPacket", |js, [packet, _, _]| {
                js.get_static(&packet, "eventsReady")?;
                Ok(js.undefined())
            })?
        } else {
            self.bind(&run.cell, Self::publish_worker)?
        };
        let events = js.opt_get_static(&w.visitor, "events")?;
        let running = js
            .invoke(&drive, &w.transport, &[input, run.effects.clone(), publish, events])
            .or_else(|e| js.member_failure(&drive, "transport.drive", e))?;
        if js.is_undefined(&w.visitor) {
            Ok((running, None))
        } else {
            let then = js.get_static(&running, "then")?;
            let result = js.invoke(&then, &running, &[self.bind(&run.cell, Self::accept_worker)?])?;
            let deliver = js.get_static(&w.visitor, "deliver")?;
            let delivery = js.invoke(
                &deliver,
                &w.visitor,
                &[
                    js.get_static(&r.ids, "runId")?,
                    js.get_static(&r.ids, "reportTraceId")?,
                    result.clone(),
                ],
            )?;
            Ok((delivery, Some(result)))
        }
    }
    fn worker_input(&self, w: &Worker<J::Value>, r: &Request<J::Value>, run: &Run<J::Value>) -> JsResult<J> {
        let js = self.js;
        let model = js.get_static(&run.effects, "modelHost")?;
        let has = |key| js.get_static(&run.slots, key).map(|value| !js.is_undefined(&value));
        let facts = [has("discoverSkills")?, has("prepareToolSources")?, has("programHost")?];
        let sources = crate::js_glue::run_effects::sources(js, facts, &r.callable)?;
        let observation = self.worker_observation(w, run)?;
        let stamp = js.call_static(&run.effects, "stamp", &[])?;
        let (span, trace) = if js.is_undefined(&w.visitor) {
            (js.undefined(), js.undefined())
        } else {
            (
                self.h("runSpanId", &[])?,
                self.h("memberTrace", &[w.member.clone(), r.request.clone(), r.schemas.clone()])?,
            )
        };
        let lifecycle = if js.is_undefined(&js.get_static(&w.catalog, "lifecycle")?) {
            js.undefined()
        } else {
            js.record_static(&[
                ("conversationId", js.get_static(&w.member, "conversationId")?),
                (
                    "instructions",
                    if self.flag(&w.driver, "instructions")? {
                        js.get_static(&w.definition, "id")?
                    } else {
                        js.undefined()
                    },
                ),
                ("overlay", js.get_static(&w.policy, "overlay")?),
            ])?
        };
        js.record_static(&[
            (
                "callerTools",
                js.opt_get_static(&js.get_static(&w.transport, "caller")?, "schemas")?,
            ),
            ("modelHost", model),
            ("requestLimit", self.worker_limit(&w.driver, &r.request)?),
            ("programs", run.programs.clone()),
            ("sessionSources", sources),
            ("observation", observation),
            ("input", js.undefined()),
            ("runId", js.get_static(&r.ids, "runId")?),
            ("traceId", js.get_static(&r.ids, "traceId")?),
            ("reportTraceId", js.get_static(&r.ids, "reportTraceId")?),
            ("stamp", stamp),
            ("spanId", span),
            ("listens", js.boolean(!js.is_undefined(&w.visitor))),
            ("traceDetails", trace),
            ("lifecycle", lifecycle),
            ("structuredOutput", js.get_static(&w.driver, "structured")?),
            ("nativeTools", js.get_static(&w.driver, "nativeTools")?),
        ])
    }
    fn publish_worker(&self, c: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let packet = args.first().cloned().unwrap_or_else(|| js.undefined());
        if self.flag(&packet, "eventsReady")? {
            let visitor = js.get_static(c, "visitor")?;
            if !js.nullish(&visitor) {
                let notify = js.get_static(&visitor, "notify")?;
                js.invoke(&notify, &visitor, &[js.get_static(&packet, "events")?, packet])?;
            }
        }
        Ok(js.undefined())
    }
    fn accept_worker(&self, c: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let result = args.first().cloned().unwrap_or_else(|| js.undefined());
        if !js.truthy(&result) {
            let empty = js.get_static(&js.get_static(c, "delivery")?, "empty")?;
            if self.is(&empty, "op", "finish")? {
                return js.get_static(&empty, "value");
            }
            let facade = js.get_static(&self.h("queueBindings", &[])?, "facade")?;
            return Err(js.throw(js.new_instance("Error", &[js.get_static(&facade, "observed")?])?));
        }
        let response = self.h("freezePacket", &[js.get_static(&result, "response")?])?;
        js.set_static(c, "response", &response)?;
        js.set_static(c, "accepted", &js.boolean(true))?;
        if let Some(found) = failure::found(js, &result)? {
            let errors = js.get_static(&js.get_static(c, "effects")?, "errors")?;
            return Err(js.throw(failure::error(js, &self.host, [&found, &response, &errors])?));
        }
        let signal = js.get_static(c, "signal")?;
        if let Err(e) = js.call_labeled(&signal, ("throwIfAborted", "signal.throwIfAborted"), &[]) {
            let hooked = js.truthy(&js.get_static(&result, "hookAborted")?);
            let e = if hooked {
                js.throw(failure::aborted(js, &self.host, [&result, &signal])?)
            } else {
                e
            };
            return self.worker_failure(c, e);
        }
        Ok(response)
    }
    fn worker_failure(&self, c: &J::Value, e: J::Error) -> JsResult<J> {
        let js = self.js;
        if !self.flag(c, "accepted")? {
            return Err(e);
        }
        let cause = js.caught(e)?;
        let report = js.get_static(&js.get_static(c, "response")?, "report")?;
        Err(js.throw(failure::reported(js, &self.host, cause, report)?))
    }
}

impl<J: Js> Flow<J> {
    fn worker_observation(&self, w: &Worker<J::Value>, run: &Run<J::Value>) -> JsResult<J> {
        let js = self.js;
        let observation = if js.is_undefined(&run.observation) {
            js.undefined()
        } else {
            self.h(
                "observationStart",
                &[
                    run.observation.clone(),
                    js.get_static(&js.get_static(&w.owner, "options")?, "observationResource")?,
                    js.get_static(&w.member, "agentId")?,
                    js.get_static(&w.member, "conversationId")?,
                ],
            )?
        };
        Ok(observation)
    }
}
