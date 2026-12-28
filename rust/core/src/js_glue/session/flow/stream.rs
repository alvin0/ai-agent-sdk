use super::drive::Ready;
use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    pub(super) fn stream(&self, d: &J::Value, (observed, silent): (bool, bool)) -> JsResult<J> {
        let js = self.js;
        let owner = js.get_static(d, "owner")?;
        let config = js.get_static(d, "configuration")?;
        let controller = js.new_instance("AbortController", &[])?;
        let profile = self.profile(&owner)?;
        let limits = [
            js.get_static(&profile, "maxEvents")?,
            js.get_static(&profile, "maxBytes")?,
        ];
        let grant = js.get_static(d, "grant")?;
        let events = if self.flag(&grant, "independent")? {
            js.construct(&js.get_static(&self.runtime, "RunEventsHandle")?, &limits)?
        } else {
            self.h(
                "queue",
                &[
                    js.record_static(&[
                        ("maxEvents", limits[0].clone()),
                        ("maxBytes", limits[1].clone()),
                        ("drained", js.boolean(true)),
                    ])?,
                    js.string(""),
                ],
            )?
        };
        let sealing = if js.is_undefined(&config) {
            js.undefined()
        } else {
            js.new_instance("AbortController", &[])?
        };
        let track = js.get_static(&grant, "track")?;
        let delivery = self.h(
            "streamDelivery",
            &[
                events.clone(),
                controller.clone(),
                sealing.clone(),
                js.boolean(!js.is_undefined(&js.opt_get_static(&config, "prepareTools")?)),
                track.clone(),
                js.boolean(observed),
            ],
        )?;
        let tracker = js.opt_get_static(&config, "lifecycleTracker")?;
        let ids = self.stream_identity(&profile, &owner)?;
        let id = js.get_static(&ids, "runId")?;
        self.scope(d, &controller)?;
        if js.truthy(&track) {
            self.lifecycle_stream(d, tracker, (&id, &delivery))?;
        }
        let events = if silent { js.undefined() } else { events };
        let stream = self.stream_slots(&events, &sealing, (&ids, &delivery))?;

        js.extend(d, &[("stream", stream), ("runId", id)])?;
        self.open_stream(d, &profile, (controller, delivery))
    }
    fn stream_slots(
        &self,
        events: &J::Value,
        sealing: &J::Value,
        (ids, delivery): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let mut stream = vec![
            ("events", events.clone()),
            ("sealing", js.opt_get_static(sealing, "signal")?),
        ];
        for key in ["traceId", "reportTraceId", "parentSpanId", "firstModel"] {
            stream.push((key, js.get_static(ids, key)?));
        }
        for key in ["notify", "settled", "sourceSnapshots"] {
            stream.push((key, js.get_static(delivery, key)?));
        }
        js.record_static(&stream)
    }
    fn stream_identity(&self, profile: &J::Value, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        if self.is(&js.get_static(profile, "bindings")?, "streamIdentity", "fresh")? {
            self.h("memberIdentity", &[])
        } else {
            js.record_static(&[
                ("firstModel", js.undefined()),
                ("runId", self.h("runTraceId", &[])?),
                (
                    "traceId",
                    js.get_static(&self.session_inputs(&js.get_static(owner, "options")?)?, "traceId")?,
                ),
                ("reportTraceId", self.h("runTraceId", &[])?),
                ("parentSpanId", self.h("runSpanId", &[])?),
            ])
        }
    }
    fn lifecycle_stream(
        &self,
        d: &J::Value,
        tracker: J::Value,
        (id, delivery): (&J::Value, &J::Value),
    ) -> JsResult<J, ()> {
        let js = self.js;
        let grant = js.get_static(d, "grant")?;
        let state = js.get_static(d, "state")?;
        let owner = js.get_static(d, "owner")?;
        let config = js.get_static(d, "configuration")?;
        if self.is(&js.get_static(&grant, "run")?, "tracker", "register")? {
            let weak = crate::js_glue::engine_handles::session_reference(js, &owner)?;
            js.call_static(&tracker, "add", &[owner, weak.clone()])?;
            js.set_static(
                &state,
                "tracking",
                &js.record_static(&[("tracker", tracker), ("reference", weak)])?,
            )?;
        }
        js.set_static(
            &state,
            "lifecycleRun",
            &js.record_static(&[
                ("runId", id.clone()),
                (
                    "oneShot",
                    js.boolean(js.equal(&js.opt_get_static(&config, "oneShot")?, &js.boolean(true))),
                ),
                ("publish", js.get_static(delivery, "closingEvent")?),
            ])?,
        )?;
        Ok(())
    }
    fn open_stream(
        &self,
        d: &J::Value,
        profile: &J::Value,
        (controller, delivery): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let state = js.get_static(d, "state")?;
        let id = js.get_static(d, "runId")?;
        let ids = js.get_static(d, "stream")?;
        let events = js.get_static(&ids, "events")?;
        let (trace, running) = if self.flag(&state, "openObserved")? && self.is(profile, "opening", "synchronous")? {
            let ready = self.prepare(d)?;
            let args = [ready.command, ready.effects, ready.publish, events];
            let opened = js.call_static(&state, "openObserved", &args)?;
            let trace = js.get_static(&opened, "traceId")?;
            js.set_static(d, "opened", &opened)?;
            (
                trace,
                self.later(self.bind(d, |f, d, _| {
                    let run = f.js.get_static(&f.js.get_static(d, "opened")?, "run")?;
                    f.finish(d, || f.invoke_run(&run))
                })?)?,
            )
        } else {
            (js.get_static(&ids, "reportTraceId")?, self.later(self.deferred(d)?)?)
        };
        let done = self.track(d, controller, running)?;
        js.call_static(&delivery, "expose", &[id, trace, done])
    }
    // These continuations take no JS arguments. Bind the three private
    // handles directly to fixed-arity entries, without a variadic adapter.
    pub(super) fn deferred(&self, d: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = js.entry("session.drive.defer", |js, [host, runtime, d]| {
            Self { js, host, runtime }.deferred_drive(&d)
        })?;
        js.bind_private(
            &entry,
            &[js.undefined(), self.host.clone(), self.runtime.clone(), d.clone()],
        )
    }
    fn deferred_drive(&self, d: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&js.get_static(d, "runId")?) {
            js.set_static(d, "runId", &self.h("runTraceId", &[])?)?;
        }
        let entry = js.entry("session.drive.prepare", |js, [host, runtime, d]| {
            let flow = Self { js, host, runtime };
            match flow.prepare(&d) {
                Ok(ready) => flow.finish(&d, || flow.start_drive(&d, ready)),
                Err(error) => {
                    flow.h("expireReleaseActive", &[js.get_static(&d, "state")?])?;
                    Err(error)
                }
            }
        })?;
        self.h(
            "adopt",
            &[js.bind_private(
                &entry,
                &[js.undefined(), self.host.clone(), self.runtime.clone(), d.clone()],
            )?],
        )
    }
    fn start_drive(&self, d: &J::Value, ready: Ready<J::Value>) -> JsResult<J> {
        let js = self.js;
        let state = js.get_static(d, "state")?;
        let drive = js.get_static(&state, "drive")?;
        let args = [
            ready.command,
            ready.effects,
            ready.publish,
            js.opt_get_static(&js.get_static(d, "stream")?, "events")?,
        ];
        js.invoke(&drive, &state, &args)
            .or_else(|e| js.member_failure(&drive, "d.state.drive", e))
    }
    fn finish(&self, d: &J::Value, run: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let success = js.get_static(&js.get_static(&js.get_static(d, "grant")?, "run")?, "success")?;
        let signal = js.get_static(&js.get_static(d, "scope")?, "signal")?;
        self.settle_drive(d, (&success, &signal), run)
    }
}
